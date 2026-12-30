//! The package repositories this machine is already set up to use.
//!
//! Instead of talking to each distribution's web service, the store reads the package
//! databases the system's own package manager keeps on disk:
//!
//! * **pacman**: `/var/lib/pacman/sync/*.db`, one per repository in `pacman.conf`. That
//!   is `core` and `extra` on Arch, plus whatever else is configured: CachyOS's
//!   `cachyos`, `cachyos-v3`, `cachyos-core-v3`, ..., Chaotic-AUR, EndeavourOS, a
//!   personal repo.
//! * **apt**: `/var/lib/apt/lists/*_Packages`, one per configured archive, suite and
//!   component, including PPAs and vendor repositories.
//! * **apk** (Alpine, postmarketOS): `/var/cache/apk/APKINDEX.*.tar.gz`, one per
//!   repository in `/etc/apk/repositories`; what is installed in `/lib/apk/db/installed`.
//!
//! This costs no network requests, needs no per-distribution code, and is exact: it
//! lists precisely what `pacman -S` or `apt install` can install here, because it is the
//! same data they use. The price is that the lists are as fresh as the last
//! `pacman -Sy` / `apt update`, and that packages of a repository the machine does not
//! have configured are not shown (they could not be installed anyway).
//!
//! Installing is left to the package manager: the store shows the command.

use super::{OnDevice, Source};
use crate::appstream::component::Component;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::model::{date_from_unix, valid_key, AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, Os, Platform};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SystemPackage {
    pub name: String,
    pub version: String,
    pub summary: String,
    /// Repository it comes from, as the person knows it: `cachyos-v3`, `extra`, `noble-updates/main`.
    pub repo: Arc<str>,
    /// As the package states it: `x86_64`, `x86_64_v3`, `any`, `amd64`, `all`.
    pub arch: Arc<str>,
    pub homepage: Arc<str>,
    pub license: Arc<str>,
    /// Download size in bytes, 0 when unknown.
    pub size: u64,
    /// The room it takes once installed, in bytes, 0 when unknown.
    pub installed: u64,
    /// `YYYY-MM-DD` build date, when the database has one.
    pub built: String,
}

/// Words that thousands of packages of one list share (the repository, the processor,
/// a licence, a project's homepage), each kept once: a list has some ninety thousand.
#[derive(Default)]
struct Words(std::collections::HashSet<Arc<str>>);

impl Words {
    fn one(&mut self, word: &str) -> Arc<str> {
        match self.0.get(word) {
            Some(known) => known.clone(),
            None => {
                let word: Arc<str> = word.into();
                self.0.insert(word.clone());
                word
            }
        }
    }
}

/// Where one kind of package database lives, and how to read it.
#[derive(Debug, Clone)]
pub enum Backend {
    /// `sync_dir` holds `<repo>.db`; `conf` gives the repositories' priority order;
    /// `local_dir` has one `name-version` directory per installed package.
    /// `off_dir` holds the lists of repositories pacman.conf has switched off, fetched
    /// by the store itself (Arch's multilib: see `fetch_multilib_list`).
    Pacman { sync_dir: PathBuf, conf: PathBuf, local_dir: PathBuf, off_dir: Option<PathBuf> },
    /// `status` is dpkg's record of what is installed.
    /// `etc` holds apt's own settings: the person's pins in `preferences`.
    Apt { lists_dir: PathBuf, status: PathBuf, etc: PathBuf },
    /// Fedora and its relatives. dnf keeps its lists in a format of its own, so it is
    /// asked for them: `dnf` is the program, `rpm` the one that says what is installed,
    /// and `cache_dirs` are watched to notice a refresh.
    Dnf { dnf: PathBuf, rpm: PathBuf, cache_dirs: Vec<PathBuf> },
    /// openSUSE. `raw_dir` holds one folder per repository, each with a
    /// `repodata/*-primary.xml` list; `rpm` says what is installed.
    Zypper { raw_dir: PathBuf, rpm: PathBuf },
    /// Alpine and postmarketOS. `cache_dir` holds one `APKINDEX.<id>.tar.gz` per
    /// repository; `installed` is apk's record of what is installed.
    Apk { cache_dir: PathBuf, installed: PathBuf },
    /// A fixed list, for the demo catalog and tests. `installed` is name -> version.
    Fixed { kind: SourceKind, packages: Vec<SystemPackage>, installed: Vec<(String, String)> },
}

impl Backend {
    pub fn system_pacman() -> Backend {
        Backend::Pacman {
            sync_dir: "/var/lib/pacman/sync".into(),
            conf: "/etc/pacman.conf".into(),
            local_dir: "/var/lib/pacman/local".into(),
            off_dir: None,
        }
    }

    /// The system's pacman, with the lists of its switched-off repositories that the
    /// store fetched into `off_dir` (see `fetch_multilib_list`).
    pub fn system_pacman_with_off(off_dir: PathBuf) -> Backend {
        match Backend::system_pacman() {
            Backend::Pacman { sync_dir, conf, local_dir, .. } => {
                Backend::Pacman { sync_dir, conf, local_dir, off_dir: Some(off_dir) }
            }
            other => other,
        }
    }
    pub fn system_apt() -> Backend {
        Backend::Apt {
            lists_dir: "/var/lib/apt/lists".into(),
            status: "/var/lib/dpkg/status".into(),
            etc: "/etc/apt".into(),
        }
    }

    pub fn system_dnf() -> Backend {
        // dnf5 run by the person (not as root) keeps lists of its own in their cache
        // folder, which they can read; the system's are root's alone once made, and
        // on a fresh install not made at all.
        let own = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
            .map(|cache| cache.join("libdnf5"));
        let mut cache_dirs: Vec<PathBuf> = own.into_iter().collect();
        cache_dirs.extend(["/var/cache/libdnf5".into(), "/var/cache/dnf".into()]);
        Backend::Dnf { dnf: "dnf".into(), rpm: "rpm".into(), cache_dirs }
    }
    pub fn system_zypper() -> Backend {
        Backend::Zypper { raw_dir: "/var/cache/zypp/raw".into(), rpm: "rpm".into() }
    }
    pub fn system_apk() -> Backend {
        Backend::Apk { cache_dir: "/var/cache/apk".into(), installed: "/lib/apk/db/installed".into() }
    }

    fn kind(&self) -> SourceKind {
        match self {
            Backend::Pacman { .. } => SourceKind::Pacman,
            Backend::Apt { .. } => SourceKind::Apt,
            Backend::Dnf { .. } => SourceKind::Dnf,
            Backend::Zypper { .. } => SourceKind::Zypper,
            Backend::Apk { .. } => SourceKind::Apk,
            Backend::Fixed { kind, .. } => *kind,
        }
    }

    /// The database files, with what is needed to notice that they changed.
    fn files(&self) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
        // The rpm families keep one folder per repository, with the lists inside.
        let repodata = |roots: &[PathBuf]| -> Vec<(PathBuf, u64, Option<SystemTime>)> {
            let mut files: Vec<_> = roots
                .iter()
                .flat_map(|root| std::fs::read_dir(root).into_iter().flatten().flatten())
                .flat_map(|repo| std::fs::read_dir(repo.path().join("repodata")).into_iter().flatten().flatten())
                .filter(|entry| entry.file_name().to_string_lossy().contains("primary.xml"))
                .filter_map(|entry| {
                    let meta = std::fs::metadata(entry.path()).ok()?;
                    meta.is_file().then(|| (entry.path(), meta.len(), meta.modified().ok()))
                })
                .collect();
            files.sort();
            files
        };
        let (dir, wanted): (&Path, fn(&str) -> bool) = match self {
            Backend::Dnf { cache_dirs, .. } => return repodata(cache_dirs),
            Backend::Zypper { raw_dir, .. } => return repodata(std::slice::from_ref(raw_dir)),
            Backend::Pacman { sync_dir, .. } => (sync_dir, |name| name.ends_with(".db")),
            Backend::Apt { lists_dir, .. } => (lists_dir, |name| {
                let base = name.trim_end_matches(".lz4").trim_end_matches(".gz").trim_end_matches(".zst");
                base.ends_with("_Packages")
            }),
            Backend::Apk { cache_dir, .. } => {
                (cache_dir, |name| name.starts_with("APKINDEX.") && name.ends_with(".tar.gz"))
            }
            Backend::Fixed { .. } => return Vec::new(),
        };
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| wanted(&entry.file_name().to_string_lossy()))
            .filter_map(|entry| {
                // Follow symlinks: `core.db` is often one.
                let meta = std::fs::metadata(entry.path()).ok()?;
                meta.is_file().then(|| (entry.path(), meta.len(), meta.modified().ok()))
            })
            .collect();
        files.sort();
        files
    }

    /// The files the package manager changes when something is installed or removed: while
    /// they are the same (see `mark_of`), so is what `installed` says. None of them there
    /// means there is nothing to go by, and it is asked every time.
    fn installed_files(&self) -> Vec<PathBuf> {
        match self {
            Backend::Fixed { .. } => Vec::new(),
            // rpm says itself where it keeps its database, which is not everywhere the same
            // (`/usr/lib/sysimage/rpm` on Fedora and openSUSE, `/usr/share/rpm` on a system
            // that is one image). SQLite writes a change beside the database first, in its
            // `-wal`, and may leave it there for a good while: the two are watched together.
            // (The older kind, Berkeley DB's `Packages`, is written through memory, which
            // need not touch its date: not watched, so rpm is asked each time.)
            Backend::Dnf { rpm, .. } | Backend::Zypper { rpm, .. } => match rpm_folder(rpm) {
                Some(dir) => ["rpmdb.sqlite", "rpmdb.sqlite-wal", "Packages.db"].map(|file| dir.join(file)).to_vec(), // (not shown)
                None => Vec::new(),
            },
            // (A folder's date changes as a package's folder in it comes or goes.)
            Backend::Pacman { local_dir, .. } => vec![local_dir.clone()],
            Backend::Apk { installed, .. } => vec![installed.clone()],
            Backend::Apt { status, .. } => vec![status.clone()],
        }
    }

    /// What the package manager says is installed: name -> version.
    fn installed(&self) -> HashMap<String, String> {
        match self {
            Backend::Fixed { installed, .. } => installed.iter().cloned().collect(),
            Backend::Dnf { rpm, .. } | Backend::Zypper { rpm, .. } => rpm_installed(rpm),
            // Directory names are `name-version-release`; the name itself may contain dashes.
            Backend::Pacman { local_dir, .. } => std::fs::read_dir(local_dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| {
                    let dir = entry.file_name().to_string_lossy().into_owned();
                    let mut parts = dir.rsplitn(3, '-');
                    let (release, version, name) = (parts.next()?, parts.next()?, parts.next()?);
                    Some((name.to_string(), format!("{version}-{release}")))
                })
                .collect(),
            Backend::Apk { installed, .. } => {
                let text = std::fs::read_to_string(installed).unwrap_or_default();
                parse_apk_index(&text, "").into_iter().map(|package| (package.name, package.version)).collect()
            }
            Backend::Apt { status, .. } => {
                let text = std::fs::read_to_string(status).unwrap_or_default();
                text.split("\n\n")
                    .filter_map(|stanza| {
                        let field = |name: &str| {
                            stanza.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')).map(str::trim)
                        };
                        // "install ok installed"; removed-but-configured packages do not count.
                        field("Status")?.ends_with(" installed").then_some(())?;
                        Some((field("Package")?.to_string(), field("Version")?.to_string()))
                    })
                    .collect()
            }
        }
    }

    /// The files the installed packages put straight in `wanted_folder` (as the package
    /// manager writes it: `usr/share/applications`) whose names end in `ending`, each by
    /// its file name with the package it belongs to. `dir` is that folder on this
    /// machine, where rpm is asked about the files it holds.
    fn owners(&self, wanted_folder: &str, ending: &str, dir: &Path) -> Vec<(String, String)> {
        let mut owners: Vec<(String, String)> = Vec::new();
        let prefix = format!("{wanted_folder}/");
        let entry_in = |line: &str| -> Option<String> {
            let file = line.trim().trim_start_matches('/').strip_prefix(prefix.as_str())?;
            (file.ends_with(ending) && !file.contains('/')).then(|| file.to_string())
        };
        match self {
            Backend::Fixed { .. } => {}
            // Each installed package has a folder with the list of its files.
            Backend::Pacman { local_dir, .. } => {
                for entry in std::fs::read_dir(local_dir).into_iter().flatten().flatten() {
                    let dir = entry.file_name().to_string_lossy().into_owned();
                    let mut parts = dir.rsplitn(3, '-');
                    let (Some(_), Some(_), Some(name)) = (parts.next(), parts.next(), parts.next()) else { continue };
                    let Ok(files) = std::fs::read_to_string(entry.path().join("files")) else { continue };
                    owners.extend(files.lines().filter_map(entry_in).map(|file| (file, name.to_string())));
                }
            }
            // dpkg keeps one list of files per package, beside its record of what is installed.
            Backend::Apt { status, .. } => {
                let info = status.parent().map(|dir| dir.join("info")).unwrap_or_default();
                for entry in std::fs::read_dir(info).into_iter().flatten().flatten() {
                    let file = entry.file_name().to_string_lossy().into_owned();
                    let Some(package) = file.strip_suffix(".list") else { continue };
                    // `vlc:amd64.list` on a system with more than one architecture.
                    let package = package.split(':').next().unwrap_or(package).to_string();
                    let Ok(files) = std::fs::read_to_string(entry.path()) else { continue };
                    owners.extend(files.lines().filter_map(entry_in).map(|file| (file, package.clone())));
                }
            }
            // apk's record of each package lists its files: a folder (`F:`), then the
            // files in it (`R:`).
            Backend::Apk { installed, .. } => {
                let text = std::fs::read_to_string(installed).unwrap_or_default();
                for record in text.split("\n\n") {
                    let mut package = "";
                    let mut folder = "";
                    for line in record.lines() {
                        match line.split_once(':') {
                            Some(("P", name)) => package = name,
                            Some(("F", path)) => folder = path,
                            Some(("R", file)) if folder == wanted_folder && !package.is_empty() => {
                                if let Some(file) = entry_in(&format!("{wanted_folder}/{file}")) {
                                    owners.push((file, package.to_string()));
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            // rpm is asked which packages the entries belong to, all together, and then
            // which files those packages hold. (Its first answer has a line for each
            // package, not for each file: a file two of them hold, the 32-bit one and the
            // 64-bit one, has two, and every file after it was taken for its neighbour's.
            // Seen on Bazzite: 279 files, 280 lines.)
            Backend::Dnf { rpm, .. } | Backend::Zypper { rpm, .. } => {
                let entries: Vec<PathBuf> = std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().ends_with(ending)))
                    .collect();
                if !entries.is_empty() {
                    let ask = |arguments: &[&str], of: &[PathBuf]| -> String {
                        let mut command = std::process::Command::new(rpm);
                        command.args(arguments).args(of).stdin(std::process::Stdio::null());
                        command.output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
                    };
                    // A file no package owns gets a sentence in place of a name.
                    let mut packages: Vec<PathBuf> = ask(&["-qf", "--qf", "%{NAME}\\n"], &entries)
                        .lines()
                        .filter(|line| !line.is_empty() && !line.contains(' '))
                        .map(PathBuf::from)
                        .collect();
                    packages.sort();
                    packages.dedup();
                    if !packages.is_empty() {
                        let files = ask(&["-q", "--qf", "[%{FILENAMES}\\t%{=NAME}\\n]"], &packages);
                        for (file, package) in files.lines().filter_map(|line| line.split_once('\t')) {
                            let held = entry_in(file).map(|file| (file, package.to_string()));
                            owners.extend(held.filter(|held| !owners.contains(held)));
                        }
                    }
                }
            }
        }
        owners
    }

    /// The installed packages that are apps a person would open: the ones that put an
    /// entry in the system's app menu. Each comes with the name its entry gives it.
    /// `menu` is where those entries are (`/usr/share/applications`).
    /// Each also comes with the menu entry it was read from, the file that says how the
    /// app is started (`None` on a made-up machine, which has no such files).
    fn installed_entries(&self, menu: &Path) -> Vec<(String, String, Option<PathBuf>)> {
        if let Backend::Fixed { installed, .. } = self {
            return installed.iter().map(|(name, _)| (name.clone(), name.clone(), None)).collect();
        }
        // Which package each menu entry belongs to, by the entry's file name.
        let mut owners = self.owners("usr/share/applications", ".desktop", menu);
        // A package's own entry before its others: Octopi's `octopi.desktop` before
        // its `octopi-cachecleaner.desktop`, which Open started. By the file's name:
        // the package's name itself (or as the last part, `org.kde.kmines`), then
        // one that has it in it, then the rest, each by name.
        let fits = |file: &str, package: &str| {
            let stem = file.strip_suffix(".desktop").unwrap_or(file).to_lowercase();
            let package = package.to_lowercase();
            match () {
                _ if stem == package || stem.ends_with(&format!(".{package}")) => 0,
                _ if stem.contains(&package) => 1,
                _ => 2,
            }
        };
        owners.sort_by(|(a, pa), (b, pb)| pa.cmp(pb).then(fits(a, pa).cmp(&fits(b, pb))).then(a.cmp(b)));
        let mut apps: Vec<(String, String, Option<PathBuf>)> = Vec::new();
        for (file, package) in owners {
            // One line per package: its own entry, else its first that is meant to be seen.
            if apps.iter().any(|(known, _, _)| *known == package) {
                continue;
            }
            let entry = menu.join(&file);
            let Ok(text) = std::fs::read_to_string(&entry) else { continue };
            if let Some(name) = menu_entry_name(&text) {
                apps.push((package, name, Some(entry)));
            }
        }
        apps.sort_by_key(|(_, name, _)| name.to_lowercase());
        apps
    }

    fn exists(&self) -> bool {
        match self {
            Backend::Fixed { .. } => true,
            // dnf itself makes the lists it is asked for (see `dnf_available`): a
            // fresh Fedora has none until then, and had no dnf source at all.
            Backend::Dnf { dnf, .. } => !self.files().is_empty() || on_path(dnf),
            // (Their lists are fetched as something is installed: see `without_lists`.)
            Backend::Apt { lists_dir: dir, .. } | Backend::Apk { cache_dir: dir, .. } => dir.is_dir(),
            _ => !self.files().is_empty(),
        }
    }

    /// The package `name` where this system has no lists yet (a Debian, Ubuntu or
    /// postmarketOS that never fetched them): for the few that other apps cannot do
    /// without, which its repositories have for certain. Only its name is known until
    /// installing it fetches the lists. [Seen on Ubuntu 26.04's own image: Flatpak "isn't in
    /// this system's software sources", and no app of Flathub's could be installed.]
    fn without_lists(&self, name: &str, platform: &Platform) -> Option<SystemPackage> {
        const SURE: [&str; 7] = ["flatpak", "snapd", "python3", "podman", "gamemode", "mangohud", "qbittorrent"]; // (not shown)
        let listless = matches!(self, Backend::Apt { .. } | Backend::Apk { .. }) && self.files().is_empty();
        let repo = platform.linux.as_ref().map(|linux| linux.distro.as_str()).filter(|distro| !distro.is_empty());
        (listless && SURE.contains(&name)).then(|| SystemPackage {
            name: name.to_string(),
            version: String::new(),
            summary: String::new(),
            repo: repo.unwrap_or("Linux").into(), // (not shown)
            arch: "all".into(),                   // (not shown)
            homepage: "".into(),
            license: "".into(),
            size: 0,
            installed: 0,
            built: String::new(),
        })
    }

    fn load(&self, platform: &Platform) -> Vec<SystemPackage> {
        match self {
            Backend::Fixed { packages, .. } => packages.clone(),
            Backend::Dnf { dnf, .. } => dnf_available(dnf, platform),
            Backend::Zypper { .. } => {
                let mut newest: HashMap<String, SystemPackage> = HashMap::new();
                for (path, _, _) in self.files() {
                    // The folder above "repodata" is the repository's name.
                    let repo = path
                        .parent()
                        .and_then(Path::parent)
                        .and_then(Path::file_name)
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let Ok(packages) = read_rpm_primary(&path, &repo) else { continue };
                    for package in packages {
                        if !matches!(arch_of(&package.arch), TargetArch::Any)
                            && arch_of(&package.arch) != TargetArch::One(platform.arch)
                        {
                            continue;
                        }
                        // The same package in "oss" and "update": zypper takes the newer, by
                        // rpm's ordering.
                        match newest.get(&package.name) {
                            Some(have)
                                if crate::version::compare_rpm(&package.version, &have.version)
                                    != std::cmp::Ordering::Greater => {}
                            _ => {
                                newest.insert(package.name.clone(), package);
                            }
                        }
                    }
                }
                let mut out: Vec<_> = newest.into_values().collect();
                out.sort_by(|a, b| a.name.cmp(&b.name));
                out
            }
            Backend::Apk { .. } => {
                // apk installs the newest it is offered, from whichever repository.
                let mut newest: HashMap<String, SystemPackage> = HashMap::new();
                for (path, _, _) in self.files() {
                    let Ok(packages) = read_apk_index(&path) else { continue };
                    for package in packages {
                        if !matches!(arch_of(&package.arch), TargetArch::Any)
                            && arch_of(&package.arch) != TargetArch::One(platform.arch)
                        {
                            continue;
                        }
                        match newest.get(&package.name) {
                            Some(have) if !crate::version::compare_apk(&package.version, &have.version).is_gt() => {}
                            _ => {
                                newest.insert(package.name.clone(), package);
                            }
                        }
                    }
                }
                let mut out: Vec<_> = newest.into_values().collect();
                out.sort_by(|a, b| a.name.cmp(&b.name));
                out
            }
            Backend::Pacman { conf, off_dir, .. } => {
                let conf_text = std::fs::read_to_string(conf).unwrap_or_default();
                // pacman keeps the list of a repository that was taken out of its
                // settings, and can install nothing from it any more. Where the settings
                // cannot be read whole, every list counts: hiding a repository that works
                // is worse than showing one that does not.
                let in_use = pacman_repos_in_use(conf);
                let order = in_use.clone().unwrap_or_else(|| pacman_repo_order(&conf_text));
                let mut by_repo: Vec<(String, Vec<SystemPackage>)> = self
                    .files()
                    .into_iter()
                    .filter_map(|(path, _, _)| {
                        let repo = path.file_stem()?.to_string_lossy().into_owned();
                        if in_use.as_ref().is_some_and(|names| !names.contains(&repo)) {
                            return None;
                        }
                        let packages = read_pacman_db(&path, &repo).ok()?;
                        Some((repo, packages))
                    })
                    .collect();
                // multilib while it is switched off: its list as the store fetched it,
                // after the rest (shown with the way to turn it on; see `compat`).
                let off = off_dir.as_ref().map(|dir| dir.join("multilib.db")).filter(|db| db.is_file());
                if let (Some(db), true) = (off, multilib_off(&conf_text)) {
                    if let Ok(packages) = read_pacman_db(&db, "multilib") {
                        if !by_repo.iter().any(|(repo, _)| repo == "multilib") {
                            by_repo.push(("multilib".to_string(), packages));
                        }
                    }
                }
                // pacman installs a name from the first repository in pacman.conf that
                // has it. List them the same way, so what is shown is what is installed.
                let rank = |repo: &str| order.iter().position(|r| r == repo).unwrap_or(usize::MAX);
                by_repo.sort_by(|a, b| rank(&a.0).cmp(&rank(&b.0)).then_with(|| a.0.cmp(&b.0)));
                let mut seen = HashMap::new();
                let mut out = Vec::new();
                for package in by_repo.into_iter().flat_map(|(_, packages)| packages) {
                    if seen.insert(package.name.clone(), ()).is_none() {
                        out.push(package);
                    }
                }
                out
            }
            Backend::Apt { lists_dir, etc, .. } => {
                // What apt would install: the version of highest priority, the newest
                // among those (see `apt_pin`).
                let pins = super::apt_pin::read_preferences(etc);
                let mut newest: HashMap<String, (i32, SystemPackage)> = HashMap::new();
                for (path, _, _) in self.files() {
                    let Ok(text) = read_maybe_compressed(&path) else { continue };
                    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                    let repo = apt_repo_label(&name);
                    let archive = super::apt_pin::archive_of(lists_dir, &name);
                    for package in parse_apt_packages(&text, &repo) {
                        // Lists for a foreign architecture (multiarch i386 on amd64) are
                        // not what "apt install name" would pick.
                        if !matches!(arch_of(&package.arch), TargetArch::Any)
                            && arch_of(&package.arch) != TargetArch::One(platform.arch)
                        {
                            continue;
                        }
                        // The same package in "noble" and "noble-updates": apt takes the
                        // newer, by dpkg's ordering, of those of the highest priority. One
                        // pinned below zero is never installed from there.
                        let priority = super::apt_pin::priority(&pins, &package.name, &archive);
                        if priority < 0 {
                            continue;
                        }
                        let better = match newest.get(&package.name) {
                            Some((had, have)) => {
                                priority > *had
                                    || (priority == *had
                                        && crate::version::compare_deb(&package.version, &have.version)
                                            == std::cmp::Ordering::Greater)
                            }
                            None => true,
                        };
                        if better {
                            newest.insert(package.name.clone(), (priority, package));
                        }
                    }
                }
                let mut out: Vec<_> = newest.into_values().map(|(_, package)| package).collect();
                out.sort_by(|a, b| a.name.cmp(&b.name));
                out
            }
        }
    }
}

/// What a menu entry's form-factor keys say its app is for: Purism's
/// `X-Purism-FormFactor` (`Mobile;` is what Phosh shows on a phone) and KDE's
/// `X-KDE-FormFactor` or `X-KDE-FormFactors` (`handset;` for phones, `mediacenter;`
/// for Plasma Bigscreen's apps, which are made for a remote). Only the entry's own
/// group counts, not its actions'.
pub fn menu_form_factors(text: &str) -> crate::model::Controls {
    let mut controls = crate::model::Controls::default();
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]"; // (not shown)
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_entry) else { continue };
        let values = || value.split(';').map(|v| v.trim().to_ascii_lowercase());
        match key.trim() {
            "X-Purism-FormFactor" => controls.touch |= values().any(|v| v == "mobile"),
            "X-KDE-FormFactor" | "X-KDE-FormFactors" => {
                for v in values() {
                    match v.as_str() {
                        "handset" => controls.touch = true,
                        "mediacenter" => controls.remote = true,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    controls
}

/// The name an app-menu entry gives its app, when the entry is one a person sees in
/// the menu: an application, not hidden, and not something that runs in a terminal.
pub fn menu_entry_name(text: &str) -> Option<String> {
    let mut in_main = false;
    let (mut name, mut kind) = (None, None);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]"; // a file format's heading (not shown)
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_main) else { continue };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "Name" => name = Some(value.to_string()),
            "Type" => kind = Some(value.to_string()),
            "NoDisplay" | "Hidden" | "Terminal" if value.eq_ignore_ascii_case("true") => return None,
            _ => {}
        }
    }
    let name =
        name.filter(|name| !name.is_empty() && name.chars().count() <= 80 && !name.chars().any(char::is_control))?;
    (kind.as_deref() == Some("Application")).then_some(name)
}

/// How an app-menu entry says its app is started: the program and what it is given.
/// The places where the menu would put a file or an address to open (`%f`, `%U`)
/// are left out, as they are when an app is started with nothing to open.
pub fn menu_entry_command(text: &str) -> Option<(String, Vec<String>)> {
    let mut in_main = false;
    let mut exec = None;
    let mut lomiri = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]"; // a file format's heading (not shown)
            continue;
        }
        if let Some((key, value)) = line.split_once('=').filter(|_| in_main) {
            if key.trim() == "Exec" {
                exec = Some(value.trim().to_string());
            } else if key.trim() == "X-Lomiri-Application-ID" {
                lomiri = Some(value.trim().to_string());
            }
        }
    }
    // Ubuntu Touch shows only the windows of apps it started itself, by their id.
    let id = lomiri.filter(|id| {
        !id.starts_with('-') && !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || "._-+~".contains(c))
    });
    if let Some(id) = id {
        return Some(("lomiri-app-launch".to_string(), vec![id])); // (not shown)
    }
    // Words are split at spaces; double quotes keep a word with spaces in it whole,
    // and a backslash inside them takes the next character as it is.
    let mut words: Vec<String> = Vec::new();
    let (mut word, mut started, mut quoted) = (String::new(), false, false);
    let exec = exec?;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => word.extend(chars.next()),
            ' ' | '\t' if !quoted => {
                if std::mem::take(&mut started) {
                    words.push(std::mem::take(&mut word));
                }
            }
            // "%%" is a percent sign; "%" and a letter is a place for something the
            // menu fills in, and nothing goes there.
            '%' => {
                if chars.next() == Some('%') {
                    word.push('%');
                    started = true;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    let mut words = words.into_iter();
    let program = words.next().filter(|program| !program.is_empty())?;
    Some((program, words.collect()))
}

/// What rpm says is installed: name -> `[epoch:]version-release`, written as the
/// repositories' lists write the versions on offer (no "0:"), so that the two can be
/// compared: without the epoch, every package that has one looked out of date.
fn rpm_installed(rpm: &Path) -> HashMap<String, String> {
    let output = std::process::Command::new(rpm)
        .args(["-qa", "--qf", "%{NAME}\\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\\n"])
        .stdin(std::process::Stdio::null())
        .output();
    let text = output.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    text.lines().filter_map(|line| line.split_once('\t')).map(|(n, v)| (n.to_string(), without_zero_epoch(v))).collect()
}

/// "0:1.2-3" is "1.2-3": the epoch is written only where there is one.
fn without_zero_epoch(version: &str) -> String {
    version.strip_prefix("0:").unwrap_or(version).to_string()
}

/// Everything dnf could install, from its own cache (`-C`: no network, no root).
/// dnf does not expand `\t` in its format, so the fields are separated by real tabs.
/// Is `program` there to be run: a path that is a file, or a name found on the PATH?
fn on_path(program: &Path) -> bool {
    if program.components().count() > 1 {
        return program.is_file();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|folder| folder.join(program).is_file())
}

/// What dnf can install, asked of dnf run as the person: from the lists it has
/// (`-C`), and where it has none yet, by having it fetch them into the person's own
/// cache (`~/.cache/libdnf5`), which takes a moment once.
/// [dnf5's per-user cache, rather than its D-Bus daemon: the daemon is a package of
/// its own (dnf5daemon-server) that a stock Fedora Workstation need not have, and
/// asking it needs polkit's leave; `dnf5 repoquery` as the person needs neither.
/// Read from Fedora 45's dnf5 as documented; run here only with a stand-in.]
fn dnf_available(dnf: &Path, platform: &Platform) -> Vec<SystemPackage> {
    parse_dnf_kept(&dnf_list(dnf, platform).0)
}

/// What dnf says of them, as it writes it, and whether it got to the end: a dnf that was
/// stopped, or failed half way, has said only part.
fn dnf_list(dnf: &Path, platform: &Platform) -> (String, bool) {
    let Some(arch) = dnf_arch(platform) else { return Default::default() };
    let format = "%{name}\t%{evr}\t%{arch}\t%{repoid}\t%{downloadsize}\t%{license}\t%{url}\t%{summary}\n";
    let archs = format!("{arch},noarch");
    let ask = |cached: bool| {
        let mut args = vec!["-q"];
        if cached {
            args.push("-C");
        }
        args.extend(["repoquery", "--available", "--latest-limit", "1", "--arch", &archs, "--qf", format]);
        std::process::Command::new(dnf)
            .args(&args)
            .stdin(std::process::Stdio::null())
            .output()
            .map(|o| (String::from_utf8_lossy(&o.stdout).into_owned(), o.status.success()))
            .unwrap_or_default()
    };
    let said = ask(true);
    match said.0.trim().is_empty() {
        true => ask(false),
        false => said,
    }
}

/// This processor, as Fedora names it.
fn dnf_arch(platform: &Platform) -> Option<&'static str> {
    match platform.arch {
        Arch::Aarch64 => Some("aarch64"),
        Arch::X86_64 => Some("x86_64"),
        _ => None,
    }
}

/// That list, each package once, by name.
fn parse_dnf_kept(text: &str) -> Vec<SystemPackage> {
    let mut packages = parse_dnf_list(text);
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    // The same name in "fedora" and "updates": keep the newer.
    packages.dedup_by(|later, earlier| {
        if later.name != earlier.name {
            return false;
        }
        if crate::version::compare_rpm(&later.version, &earlier.version) == std::cmp::Ordering::Greater {
            std::mem::swap(later, earlier);
        }
        true
    });
    packages
}

/// One package per line: name, version, architecture, repository, size, licence,
/// homepage, summary, separated by tabs.
pub fn parse_dnf_list(text: &str) -> Vec<SystemPackage> {
    let mut words = Words::default();
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.splitn(8, '\t').collect();
            let [name, version, arch, repo, size, license, url, summary] = fields.as_slice() else { return None };
            (!name.is_empty() && !version.is_empty()).then(|| SystemPackage {
                name: name.to_string(),
                version: version.to_string(),
                summary: summary.to_string(),
                repo: words.one(repo),
                arch: words.one(arch),
                homepage: words.one(url),
                license: words.one(license),
                size: size.parse().unwrap_or(0),
                installed: 0,
                built: String::new(),
            })
        })
        .collect()
}

/// Read an rpm repository's `primary.xml`, as createrepo writes it: one element per
/// line apart from descriptions. Read as a stream; the whole list is far too big to
/// hold in memory at once (openSUSE's is 170 MB).
pub fn read_rpm_primary(path: &Path, repo: &str) -> Result<Vec<SystemPackage>> {
    use std::io::BufRead;
    let reader = std::io::BufReader::with_capacity(1 << 16, open_maybe_compressed(path)?);
    let text_of = |line: &str, tag: &str| -> Option<String> {
        let rest = line.strip_prefix('<')?.strip_prefix(tag)?.strip_prefix('>')?;
        Some(unescape_xml(rest.split("</").next().unwrap_or(rest)))
    };
    let attr = |line: &str, name: &str| -> Option<String> {
        let at = line.find(&format!(" {name}=\""))? + name.len() + 3;
        Some(unescape_xml(&line[at..at + line[at..].find('"')?]))
    };
    let mut out = Vec::new();
    let mut words = Words::default();
    let mut current: Option<SystemPackage> = None;
    for line in reader.lines() {
        // A line that is not text (it should not happen) ends the list rather than failing it.
        let Ok(line) = line else { break };
        let line = line.trim_start();
        if line.starts_with("<package ") {
            current = Some(SystemPackage {
                name: String::new(),
                version: String::new(),
                summary: String::new(),
                repo: words.one(repo),
                arch: words.one(""),
                homepage: words.one(""),
                license: words.one(""),
                size: 0,
                installed: 0,
                built: String::new(),
            });
            continue;
        }
        let Some(package) = current.as_mut() else { continue };
        if line.starts_with("</package>") {
            if let Some(done) =
                current.take().filter(|p| !p.name.is_empty() && !p.version.is_empty() && &*p.arch != "src")
            {
                out.push(done);
            }
        } else if let Some(name) = text_of(line, "name") {
            package.name = name;
        } else if let Some(arch) = text_of(line, "arch") {
            package.arch = words.one(if arch == "noarch" { "any" } else { &arch });
        } else if line.starts_with("<version ") {
            let (epoch, ver, rel) = (attr(line, "epoch"), attr(line, "ver"), attr(line, "rel"));
            let ver = [ver.unwrap_or_default(), rel.unwrap_or_default()].join("-").trim_end_matches('-').to_string();
            package.version = match epoch.as_deref() {
                Some("0") | Some("") | None => ver,
                Some(epoch) => format!("{epoch}:{ver}"),
            };
        } else if let Some(summary) = text_of(line, "summary") {
            package.summary = summary;
        } else if let Some(url) = text_of(line, "url") {
            package.homepage = words.one(&url);
        } else if line.starts_with("<size ") {
            package.size = attr(line, "package").and_then(|s| s.parse().ok()).unwrap_or(0);
        } else if line.starts_with("<time ") {
            let built = attr(line, "build").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
            package.built = date_from_unix(built);
        } else if let Some(license) = text_of(line, "rpm:license") {
            package.license = words.one(&license);
        }
    }
    Ok(out)
}

fn unescape_xml(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Repository names from `pacman.conf`, in the order pacman consults them.
pub fn pacman_repo_order(conf: &str) -> Vec<String> {
    conf.lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix('[')?.strip_suffix(']'))
        .filter(|section| *section != "options")
        .map(str::to_string)
        .collect()
}

/// The repositories pacman uses, in its order, with those its settings bring in with
/// `Include`. None where a file named there cannot be read, or none is named at all.
/// [Written from pacman.conf's manual, tried with made-up files.]
fn pacman_repos_in_use(conf: &Path) -> Option<Vec<String>> {
    fn read(path: &Path, depth: usize, names: &mut Vec<String>) -> Option<()> {
        // (pacman itself stops at ten files, one inside the other.)
        if depth > 10 {
            return None;
        }
        for line in std::fs::read_to_string(path).ok()?.lines().map(str::trim) {
            if let Some(section) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
                if section != "options" && !names.iter().any(|name| name == section) {
                    names.push(section.to_string());
                }
            } else if let Some((_, named)) = line.split_once('=').filter(|(key, _)| key.trim() == "Include") {
                let named = Path::new(named.trim());
                let (folder, file) = (named.parent()?, named.file_name()?.to_str()?);
                let special = |text: &str| text.contains(['?', '[', '{', '~']);
                if special(named.to_str()?) || folder.to_str()?.contains('*') {
                    return None;
                }
                if !file.contains('*') {
                    read(named, depth + 1, names)?;
                    continue;
                }
                // Several files by one pattern, in the order of their names. No file at
                // all is nothing to include, as pacman has it.
                if !folder.exists() {
                    continue;
                }
                let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
                    .ok()?
                    .flatten()
                    .filter(|entry| {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        !name.starts_with('.') && super::apt_pin::glob(file, &name)
                    })
                    .map(|entry| entry.path())
                    .collect();
                files.sort();
                for file in files {
                    read(&file, depth + 1, names)?;
                }
            }
        }
        Some(())
    }
    let mut names = Vec::new();
    read(conf, 0, &mut names)?;
    (!names.is_empty()).then_some(names)
}

/// Read a file that may be gzip, zstd or lz4 compressed, going by its first bytes.
fn open_maybe_compressed(path: &Path) -> Result<Box<dyn Read>> {
    let mut file = std::fs::File::open(path)?;
    let mut magic = [0u8; 4];
    let read = file.read(&mut magic)?;
    let file = std::io::Cursor::new(magic[..read].to_vec()).chain(file);
    Ok(match &magic[..read] {
        [0x1f, 0x8b, ..] => Box::new(flate2::read::MultiGzDecoder::new(file)),
        [0x28, 0xb5, 0x2f, 0xfd] => Box::new(
            ruzstd::decoding::StreamingDecoder::new(file)
                .map_err(|e| Error::Parse(format!("{}: {e}", path.display())))?,
        ),
        [0x04, 0x22, 0x4d, 0x18] => Box::new(lz4_flex::frame::FrameDecoder::new(file)),
        [0xfd, b'7', b'z', b'X'] => {
            return Err(Error::Unsupported(format!("{} is xz-compressed, which is not supported yet", path.display())))
        }
        _ => Box::new(file),
    })
}

fn read_maybe_compressed(path: &Path) -> Result<String> {
    let mut bytes = Vec::new();
    open_maybe_compressed(path)?.read_to_end(&mut bytes)?;
    // (Text as it should be is taken as it is, not copied.)
    Ok(String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

/// The folder in the cache where the store keeps the lists of pacman's switched-off
/// repositories it fetched itself (see `fetch_multilib_list`).
pub const OFF_LISTS: &str = "pacman-off"; // (not shown)

/// Is Arch's multilib in this pacman.conf but commented out, as a fresh Arch has it
/// (`#[multilib]`, `#Include = /etc/pacman.d/mirrorlist`)? Not where it is on.
pub fn multilib_off(conf: &str) -> bool {
    let on = conf.lines().any(|line| line.trim() == "[multilib]");
    let commented =
        conf.lines().any(|line| line.trim().strip_prefix('#').is_some_and(|rest| rest.trim() == "[multilib]"));
    commented && !on
}

/// Where multilib's list comes from while it is off: the first server of the mirror
/// list its commented-out section names (else Arch's own list), for this processor.
/// `multilib.db` is fetched only to show what multilib has; turning multilib on lets
/// pacman fetch and check it itself. [Read as pacman.conf and mirrorlist are written;
/// tried only with made-up files.]
pub fn multilib_list_address(conf: &str, mirrors: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut inside = false;
    let mut include = None;
    for line in conf.lines() {
        let plain = line.trim().trim_start_matches('#').trim();
        if plain.starts_with('[') {
            inside = plain == "[multilib]";
            continue;
        }
        if inside {
            if let Some(path) = plain.strip_prefix("Include").map(|rest| rest.trim_start_matches([' ', '=']).trim()) {
                include = Some(path.to_string());
                break;
            }
        }
    }
    let list = mirrors(include.as_deref().unwrap_or("/etc/pacman.d/mirrorlist"))?; // (not shown)
    let server = list.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("Server")?.trim_start().strip_prefix('=')?;
        Some(rest.trim().to_string())
    })?;
    let base = server.replace("$repo", "multilib").replace("$arch", "x86_64"); // (not shown)
    (base.starts_with("https://") || base.starts_with("http://"))
        .then(|| format!("{}/multilib.db", base.trim_end_matches('/')))
}

/// Fetch multilib's list into `into` (as `multilib.db`) while pacman.conf has it off,
/// so that its packages (Steam) can be shown with the way to turn it on. Nothing
/// where it is on, or no mirror is named. Again only once a day.
pub fn fetch_multilib_list(http: &dyn crate::http::Http, into: &Path) -> Result<bool> {
    let conf = std::fs::read_to_string("/etc/pacman.conf").unwrap_or_default(); // (not shown)
    if !multilib_off(&conf) {
        return Ok(false);
    }
    let db = into.join("multilib.db");
    let fresh = std::fs::metadata(&db)
        .and_then(|meta| meta.modified())
        .is_ok_and(|when| when.elapsed().is_ok_and(|age| age.as_secs() < 24 * 3600));
    if fresh {
        return Ok(false);
    }
    let Some(url) = multilib_list_address(&conf, &|path| std::fs::read_to_string(path).ok()) else { return Ok(false) };
    std::fs::create_dir_all(into)?;
    let part = into.join("multilib.db.part");
    http.download(&url, &part, &mut |_, _| true)?;
    // (Only a list pacman can read takes the place of the one before.)
    read_pacman_db(&part, "multilib")?;
    std::fs::rename(&part, &db)?;
    Ok(true)
}

/// A pacman sync database: a (compressed) tar with one `name-version/desc` per package.
pub fn read_pacman_db(path: &Path, repo: &str) -> Result<Vec<SystemPackage>> {
    let mut archive = tar::Archive::new(open_maybe_compressed(path)?);
    let mut packages = Vec::new();
    let mut words = Words::default();
    for entry in archive.entries()? {
        let mut entry = entry?;
        if !entry.path()?.to_string_lossy().ends_with("/desc") {
            continue;
        }
        let mut text = String::new();
        if entry.read_to_string(&mut text).is_err() {
            continue;
        }
        if let Some(mut package) = parse_pacman_desc(&text, repo) {
            for word in [&mut package.repo, &mut package.arch, &mut package.homepage, &mut package.license] {
                *word = words.one(word);
            }
            packages.push(package);
        }
    }
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(packages)
}

/// One `desc` file: `%KEY%` on a line, its values on the following lines, a blank line.
pub fn parse_pacman_desc(text: &str, repo: &str) -> Option<SystemPackage> {
    let mut fields: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut key = None;
    for line in text.lines() {
        let line = line.trim_end();
        if let Some(name) = line.strip_prefix('%').and_then(|l| l.strip_suffix('%')) {
            key = Some(name);
        } else if line.is_empty() {
            key = None;
        } else if let Some(key) = key {
            fields.entry(key).or_default().push(line);
        }
    }
    let first = |key: &str| fields.get(key).and_then(|v| v.first()).copied().unwrap_or_default().to_string();
    let name = first("NAME");
    let version = first("VERSION");
    if name.is_empty() || version.is_empty() {
        return None;
    }
    Some(SystemPackage {
        name,
        version,
        summary: first("DESC"),
        repo: repo.into(),
        arch: first("ARCH").into(),
        homepage: first("URL").into(),
        license: fields.get("LICENSE").map(|l| l.join(", ")).unwrap_or_default().into(),
        size: first("CSIZE").parse().unwrap_or(0),
        installed: first("ISIZE").parse().unwrap_or(0),
        built: first("BUILDDATE").parse::<i64>().map(date_from_unix).unwrap_or_default(),
    })
}

/// An apk repository's index (`APKINDEX.tar.gz`): gzip streams one after another (its
/// signature, then the index), which make one tar holding `DESCRIPTION` (the
/// repository's own line, "v3.23.0-123-gabcdef") and `APKINDEX`. The repository is
/// named by its description.
pub fn read_apk_index(path: &Path) -> Result<Vec<SystemPackage>> {
    let mut archive = tar::Archive::new(open_maybe_compressed(path)?);
    archive.set_ignore_zeros(true);
    let (mut description, mut index) = (String::new(), String::new());
    for entry in archive.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.to_string_lossy().into_owned();
        let into = match name.as_str() {
            "DESCRIPTION" => &mut description, // (not shown)
            "APKINDEX" => &mut index,          // (not shown)
            _ => continue,
        };
        let _ = entry.read_to_string(into);
    }
    if index.is_empty() {
        let said = format!("{}: no APKINDEX in it", path.display()); // (not shown)
        return Err(Error::Parse(said));
    }
    // (A description that is only the repository's version, "v3.24.4-370-g0bac0979b35"
    // as postmarketOS's and Alpine's are, says nothing a person can tell a source by:
    // the page read "From v3.24.4-370-g0bac0979b35".)
    let versioned =
        description.trim().strip_prefix('v').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    let repo = match description.trim() {
        _ if versioned => "apk".to_string(), // (not shown)
        "" => "apk".to_string(),             // (not shown)
        said => said.to_string(),
    };
    Ok(parse_apk_index(&index, &repo))
}

/// apk's own list format, of an index or of what is installed: one record per
/// package, its lines `X:value` by a letter (`P` name, `V` version, `A` processor, `T`
/// description, `U` homepage, `L` licence, `S` size, `I` size installed, `t` built,
/// as seconds since 1970), records apart by a blank line.
pub fn parse_apk_index(text: &str, repo: &str) -> Vec<SystemPackage> {
    let mut packages = Vec::new();
    let mut words = Words::default();
    for record in text.split("\n\n") {
        let mut package = SystemPackage { repo: words.one(repo), ..Default::default() };
        for line in record.lines() {
            let Some((letter, value)) = line.split_once(':') else { continue };
            match letter {
                "P" => package.name = value.to_string(),
                "V" => package.version = value.to_string(),
                "A" => package.arch = words.one(value),
                "T" => package.summary = value.to_string(),
                "U" => package.homepage = words.one(value),
                "L" => package.license = words.one(value),
                "S" => package.size = value.parse().unwrap_or(0),
                "I" => package.installed = value.parse().unwrap_or(0),
                "t" => package.built = value.parse::<i64>().map(date_from_unix).unwrap_or_default(),
                _ => {}
            }
        }
        // ("noarch" is apk's word for any processor.)
        if &*package.arch == "noarch" {
            package.arch = words.one("any"); // (not shown)
        }
        if !package.name.is_empty() && !package.version.is_empty() && !apk_part(&package.name) {
            packages.push(package);
        }
    }
    packages
}

/// A piece split off a package for its own sake (its manual, its translations, its
/// shell completions, its service script): not an app, and each was listed as one.
fn apk_part(name: &str) -> bool {
    const PARTS: [&str; 9] = [
        "-doc",
        "-lang",
        "-dbg",
        "-openrc",
        "-pyc",
        "-bash-completion",
        "-zsh-completion",
        "-fish-completion",
        "-systemd",
    ]; // (not shown)
    PARTS.iter().any(|part| name.ends_with(part))
}

/// An apt `Packages` index: stanzas of `Field: value` separated by blank lines.
pub fn parse_apt_packages(text: &str, repo: &str) -> Vec<SystemPackage> {
    let mut packages = Vec::new();
    let mut words = Words::default();
    let repo = words.one(repo);
    let none = words.one("");
    for stanza in text.split("\n\n") {
        let mut package = SystemPackage {
            repo: repo.clone(),
            arch: none.clone(),
            homepage: none.clone(),
            license: none.clone(),
            ..Default::default()
        };
        for line in stanza.lines() {
            // Continuation lines (long descriptions, multi-line fields) start with a space.
            if line.starts_with([' ', '\t']) {
                continue;
            }
            let Some((field, value)) = line.split_once(':') else { continue };
            let value = value.trim();
            match field {
                "Package" => package.name = value.to_string(),
                "Version" => package.version = value.to_string(),
                "Architecture" => package.arch = words.one(value),
                "Description" => package.summary = value.to_string(),
                "Homepage" => package.homepage = words.one(value),
                "Size" => package.size = value.parse().unwrap_or(0),
                // Counted in units of 1024 bytes. [Not run against a real apt list.]
                "Installed-Size" => package.installed = value.parse::<u64>().unwrap_or(0).saturating_mul(1024),
                _ => {}
            }
        }
        if !package.name.is_empty() && !package.version.is_empty() {
            packages.push(package);
        }
    }
    packages
}

/// `archive.ubuntu.com_ubuntu_dists_noble-updates_main_binary-amd64_Packages.lz4`
/// becomes `noble-updates/main`; anything unusual falls back to the host name.
pub fn apt_repo_label(file_name: &str) -> String {
    let parts: Vec<&str> = file_name.split('_').collect();
    match parts.iter().position(|p| *p == "dists") {
        Some(i) if parts.len() > i + 2 && !parts[i + 2].starts_with("binary-") => {
            format!("{}/{}", parts[i + 1], parts[i + 2])
        }
        Some(i) if parts.len() > i + 1 => parts[i + 1].to_string(),
        _ => parts.first().copied().unwrap_or("apt").to_string(),
    }
}

/// What a package's architecture string means for this store. CachyOS's optimised
/// repositories label packages `x86_64_v3` / `x86_64_v4`; they are x86_64 code for newer
/// CPUs, and a machine only has such a repository configured if its CPU qualifies.
fn arch_of(arch: &str) -> TargetArch {
    match arch {
        "any" | "all" | "" => TargetArch::Any,
        "x86_64" | "amd64" | "x86_64_v2" | "x86_64_v3" | "x86_64_v4" | "znver4" | "znver5" => {
            TargetArch::One(Arch::X86_64)
        }
        "aarch64" | "arm64" => TargetArch::One(Arch::Aarch64),
        "i686" | "i386" | "pentium4" => TargetArch::One(Arch::X86),
        "armv7h" | "armhf" | "armel" => TargetArch::One(Arch::Arm32),
        "riscv64" => TargetArch::One(Arch::Riscv64),
        _ => TargetArch::Foreign(crate::asset::ANOTHER_PROCESSOR),
    }
}

/// Libraries, headers, documentation and debug symbols: real packages, rarely what
/// someone searching a store is after. They are listed after everything else.
fn is_supporting_package(name: &str) -> bool {
    const PREFIXES: [&str; 5] = ["lib", "lib32-", "python3-", "gir1.2-", "golang-"];
    const SUFFIXES: [&str; 12] = [
        "-dev", "-devel", "-doc", "-docs", "-dbg", "-dbgsym", "-debug", "-data", "-common", "-headers", "-bin", "-l10n",
    ];
    let lower = name.to_lowercase();
    // "libreoffice" and "librewolf" are applications that happen to start with "lib".
    let library = PREFIXES.iter().any(|p| lower.starts_with(p)) && !lower.starts_with("libre");
    // Translations and plug-ins come by the dozen ("firefox-esr-l10n-af",
    // "vlc-plugin-qt") and would bury the application they belong to.
    const PARTS: [&str; 8] = ["l10n", "i18n", "locale", "locales", "langpack", "plugin", "plugins", "help"];
    let part = lower.split('-').skip(1).any(|word| PARTS.contains(&word));
    library || part || SUFFIXES.iter().any(|s| lower.ends_with(s))
}

type Fingerprint = Vec<(PathBuf, u64, Option<SystemTime>)>;

/// How a record of what is installed stood: each of its files with its size, its date and
/// (where the system tells) when anything about it was last changed and which file it is.
/// Those last two cannot be set back, as a date can: the files of a system that is one
/// image are all dated 1970, whatever is in them.
type Mark = Vec<(PathBuf, u64, Option<SystemTime>, [i64; 3])>;

/// Every installed package with its version, and the record it was read from.
type InstalledList = (Mark, Arc<HashMap<String, String>>);

/// These files as they stand now, those that are there.
fn mark_of(files: &[PathBuf]) -> Mark {
    let changed = |_meta: &std::fs::Metadata| -> [i64; 3] {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            [_meta.ctime(), _meta.ctime_nsec(), _meta.ino() as i64]
        }
        #[cfg(not(unix))]
        [0; 3]
    };
    files
        .iter()
        .filter_map(|file| {
            let meta = std::fs::metadata(file).ok()?;
            Some((file.clone(), meta.len(), meta.modified().ok(), changed(&meta)))
        })
        .collect()
}

/// Was one of these written to a moment ago? What is read then may be out of date with
/// nothing to show for it: a clock that ticks every few milliseconds gives the change
/// after the reading the same date as the one before.
fn just_written(mark: &Mark) -> bool {
    let settled = |at: SystemTime| at.elapsed().is_ok_and(|age| age > std::time::Duration::from_secs(2));
    mark.iter().any(|(_, _, modified, _)| !modified.is_some_and(settled))
}

/// Where this rpm keeps its database, asked of it (a few milliseconds) once for each rpm
/// there is: here one, in the tests several.
fn rpm_folder(rpm: &Path) -> Option<PathBuf> {
    static FOLDERS: Mutex<Vec<(PathBuf, Option<PathBuf>)>> = Mutex::new(Vec::new());
    let mut folders = FOLDERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, folder)) = folders.iter().find(|(known, _)| known == rpm) {
        return folder.clone();
    }
    let said = std::process::Command::new(rpm)
        .args(["--eval", "%{_dbpath}"]) // (not shown)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success());
    let folder = said
        .map(|out| PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
        .filter(|folder| folder.is_absolute() && folder.is_dir());
    folders.push((rpm.to_path_buf(), folder.clone()));
    folder
}

/// The settings that decide which of its lists dnf answers from, and what it leaves out.
/// A list switched off, a package held or a new release of the system changes the answer
/// and none of the lists. As text, not by their dates (see `Mark`).
/// [The places as dnf5's manual names them, and dnf 4's.]
const DNF_SETTINGS: [&str; 5] =
    ["/etc/dnf", "/etc/yum.repos.d", "/etc/distro.repos.d", "/usr/share/dnf5", "/etc/os-release"]; // (not shown)

/// Add what these files, and those in these folders, say to `said`, with their names.
fn settings_in(place: &Path, deep: usize, said: &mut sha2::Sha256) {
    use sha2::Digest;
    if place.is_dir() {
        let mut inside: Vec<PathBuf> =
            std::fs::read_dir(place).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        inside.sort();
        for path in inside.iter().filter(|_| deep > 0) {
            settings_in(path, deep - 1, said);
        }
    } else if std::fs::metadata(place).is_ok_and(|meta| meta.is_file() && meta.len() < 1024 * 1024) {
        let text = std::fs::read(place).unwrap_or_default();
        said.update(format!("{} {}\n", place.display(), text.len()));
        said.update(text);
    }
}

/// Is a package's version (`1:3.0.4-6+deb13u1`) the one its makers call this (`3.0.4`)?
fn same_version(package: &str, made: &str) -> bool {
    let package = package.split_once(':').map_or(package, |(_, rest)| rest);
    let package = package.rsplit_once('-').map_or(package, |(version, _)| version);
    let made = made.trim().trim_start_matches('v');
    let rest = package.strip_prefix(made).filter(|_| !made.is_empty());
    // (`3.0.4+dfsg` and `3.0.4~rc1`: the first is that version with something left out
    // of it, the second came before it.)
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('+'))
}

pub struct SystemRepos {
    backend: Backend,
    platform: Platform,
    /// Parsed databases, kept until the files on disk change.
    cache: Mutex<Option<(Fingerprint, Arc<Vec<SystemPackage>>)>>,
    /// Where the distribution keeps its AppStream catalog, and the catalog once read:
    /// what kind of app each package is, with no network request.
    appstream: Vec<std::path::PathBuf>,
    kinds: std::sync::OnceLock<crate::appstream::Components>,
    /// The language the person reads, and the last app whose page asked for all that is
    /// on this device about it, in that language: a page asks for several things in turn.
    language: Arc<std::sync::RwLock<String>>,
    whole: Mutex<Option<Whole>>,
    /// Where installed apps keep their own AppStream files, as the package manager names
    /// the folder and where it is here (`usr/share/metainfo`); and, once read, what each
    /// installed package's file declares about the devices its app is for.
    metainfo: Vec<(String, PathBuf)>,
    /// The system's app menu, where installed packages put their entries.
    menu: PathBuf,
    declared: std::sync::OnceLock<HashMap<String, Installed>>,
    /// What is installed, kept until the package manager's own record changes.
    installed: Mutex<Option<InstalledList>>,
    /// Where what dnf listed is kept from one start to the next, with what its own
    /// lists were then (see `kept_in`).
    kept: Option<PathBuf>,
    /// dnf's settings (see `DNF_SETTINGS`), a test's elsewhere.
    settings: Vec<PathBuf>,
}

/// All that is on this device about one app: the package, the language it was read in,
/// and what was found.
type Whole = (String, String, Option<Arc<Component>>);

/// What an installed package's own files say about the devices its app is for.
#[derive(Debug, Clone, Copy, Default)]
struct Installed {
    /// Its AppStream file's word, where it declares anything: it stands in for the
    /// catalog's, being the installed version's.
    own: Option<crate::model::Controls>,
    /// What its menu entries' form-factor keys say, added to whatever else is known.
    menu: crate::model::Controls,
}

impl SystemRepos {
    pub fn new(backend: Backend, platform: Platform) -> SystemRepos {
        SystemRepos {
            backend,
            platform,
            cache: Mutex::new(None),
            appstream: crate::appstream::system_dirs(),
            kinds: std::sync::OnceLock::new(),
            language: Default::default(),
            whole: Mutex::new(None),
            metainfo: ["usr/share/metainfo", "usr/share/appdata"]
                .into_iter()
                .map(|folder| (folder.to_string(), PathBuf::from("/").join(folder)))
                .collect(),
            menu: PathBuf::from("/usr/share/applications"),
            declared: std::sync::OnceLock::new(),
            installed: Mutex::new(None),
            kept: None,
            settings: DNF_SETTINGS.iter().map(PathBuf::from).collect(),
        }
    }

    /// What is installed (name -> version), read again only once something was
    /// installed or removed: a search asks, and `rpm -qa` alone takes a second or two.
    fn installed(&self) -> Arc<HashMap<String, String>> {
        let files = self.backend.installed_files();
        let mut kept = self.installed.lock().unwrap_or_else(|e| e.into_inner());
        // (Looked at before the list is read: a change while it is being read shows at
        // the next asking.)
        let mark = mark_of(&files);
        if let Some((seen, installed)) = kept.as_ref() {
            if *seen == mark {
                return installed.clone();
            }
        }
        let installed = Arc::new(self.backend.installed());
        // An rpm that could not answer just now (its database locked) said nothing, which
        // is not "nothing is installed".
        let keep = !mark.is_empty() && !installed.is_empty() && !just_written(&mark);
        *kept = keep.then(|| (mark, installed.clone()));
        installed
    }

    /// Can `installed` be answered without asking rpm? The other package managers'
    /// records are one file or folder, read in a moment.
    fn installed_ready(&self) -> bool {
        if !matches!(self.backend, Backend::Dnf { .. } | Backend::Zypper { .. }) {
            return true;
        }
        let Ok(kept) = self.installed.try_lock() else { return false };
        kept.as_ref().is_some_and(|(seen, _)| *seen == mark_of(&self.backend.installed_files()))
    }

    /// Keep what dnf listed in this folder: asking it takes seconds at every start, and
    /// its answer changes only when its lists do. The other package managers' lists are
    /// read as they are, faster than a copy would be written.
    pub fn kept_in(mut self, dir: &Path) -> SystemRepos {
        self.kept = matches!(self.backend, Backend::Dnf { .. }).then(|| dir.join("dnf-list.txt"));
        self
    }

    /// What the kept list stands for, as its first line says it: dnf's lists as they are
    /// on disk, its settings, this processor, this version of Crumpet Fetch and the
    /// list's own length. `None` where dnf has no lists that can be seen: nothing would
    /// tell that they had changed.
    fn kept_as(&self, mark: &Fingerprint) -> Option<String> {
        use sha2::Digest;
        if mark.is_empty() {
            return None;
        }
        let mut said = sha2::Sha256::new();
        said.update(format!("{} {:?}\n", env!("CARGO_PKG_VERSION"), self.platform.arch));
        for (file, length, modified) in mark {
            let at = modified.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default();
            said.update(format!("{} {length} {}\n", file.display(), at.as_nanos()));
        }
        for place in &self.settings {
            settings_in(place, 3, &mut said);
        }
        Some(crate::http::hex(&said.finalize()))
    }

    /// The list, from the copy kept while it is of the lists as they are now.
    fn load(&self, mark: &Fingerprint) -> Vec<SystemPackage> {
        let (Some(file), Backend::Dnf { dnf, .. }) = (&self.kept, &self.backend) else {
            return self.backend.load(&self.platform);
        };
        let wanted = self.kept_as(mark);
        if let (Some(wanted), Ok(text)) = (&wanted, std::fs::read_to_string(file)) {
            // The first line: what it stands for, and how long the list after it is. One
            // that is cut short, or not of the lists as they are, is asked for anew.
            let (first, list) = text.split_once('\n').unwrap_or_default();
            if first == format!("{wanted} {}", list.len()) {
                return parse_dnf_kept(list);
            }
        }
        let (text, whole) = dnf_list(dnf, &self.platform);
        // Kept only where the lists are the same after as before: asked for the first
        // time dnf fetches them meanwhile, and another program may refresh them at any
        // moment, and there is no telling which ones it answered from. (`packages` sees
        // that they changed, and asks again.)
        if let Some(wanted) = wanted.filter(|_| whole && !text.trim().is_empty()) {
            if self.kept_as(&self.backend.files()).as_ref() == Some(&wanted) {
                // On the disk whole before it takes the old one's place.
                let _ = crate::library::write_private(file, format!("{wanted} {}\n{text}", text.len()).as_bytes());
            }
        }
        parse_dnf_kept(&text)
    }

    /// The person's language, as the catalog of sources knows it.
    pub fn speaking(mut self, language: Arc<std::sync::RwLock<String>>) -> SystemRepos {
        self.language = language;
        self
    }

    /// All that is on this device about the app a package installs: the distribution's
    /// catalog, else the installed copy's own file (Alpine and Fedora have no catalog
    /// until a software centre fetches one). Nothing is asked of anybody.
    fn whole(&self, package: &str) -> Option<Arc<Component>> {
        let language = self.language.read().map(|language| language.clone()).unwrap_or_default();
        let mut kept = self.whole.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((of, spoken, found)) = kept.as_ref() {
            if of == package && *spoken == language {
                return found.clone();
            }
        }
        let own = || {
            // (rpm is asked whose each file is, which takes a moment: only for what is
            // installed.)
            self.installed().get(package)?;
            self.metainfo.iter().filter(|(_, dir)| dir.is_dir()).find_map(|(folder, dir)| {
                let files = self.backend.owners(folder, ".xml", dir).into_iter();
                files.filter(|(_, owner)| owner == package).find_map(|(file, _)| {
                    let text = std::fs::read_to_string(dir.join(file)).ok()?;
                    crate::appstream::entry_of_metainfo(&text, &language)
                })
            })
        };
        let found = crate::appstream::entry_of_package(&self.appstream, package, &language).or_else(own).map(Arc::new);
        *kept = Some((package.to_string(), language, found.clone()));
        found
    }

    /// Read the AppStream catalog from these folders instead (a test's).
    pub fn with_appstream(mut self, dirs: Vec<std::path::PathBuf>) -> SystemRepos {
        self.appstream = dirs;
        self
    }

    /// Read installed apps' own AppStream files from this folder instead (a test's).
    pub fn with_metainfo(mut self, dir: PathBuf) -> SystemRepos {
        self.metainfo = vec![("usr/share/metainfo".to_string(), dir)];
        self
    }

    /// Read dnf's settings from these places instead (a test's).
    #[cfg(all(test, unix))]
    fn with_settings(mut self, places: Vec<PathBuf>) -> SystemRepos {
        self.settings = places;
        self
    }

    /// Read installed apps' menu entries from this folder instead (a test's).
    pub fn with_menu(mut self, dir: PathBuf) -> SystemRepos {
        self.menu = dir;
        self
    }

    /// What the installed packages' own files declare about the devices their apps are
    /// for, by package, read the first time it is needed: their AppStream files
    /// (`/usr/share/metainfo`) and the form-factor keys of their menu entries.
    /// postmarketOS has no catalog of its own until its software centre fetches one; these
    /// files are on every system, and they are the installed version's word.
    fn declared(&self) -> &HashMap<String, Installed> {
        self.declared.get_or_init(|| {
            let mut declared: HashMap<String, Installed> = HashMap::new();
            for (folder, dir) in self.metainfo.iter().filter(|(_, dir)| dir.is_dir()) {
                for (file, package) in self.backend.owners(folder, ".xml", dir) {
                    let Ok(text) = std::fs::read_to_string(dir.join(&file)) else { continue };
                    if let Some(relations) = crate::appstream::relations::Relations::of_metainfo(&text) {
                        let installed = declared.entry(package).or_default();
                        installed.own = installed.own.or(Some(relations.controls()));
                    }
                }
            }
            if self.menu.is_dir() {
                for (file, package) in self.backend.owners("usr/share/applications", ".desktop", &self.menu) {
                    let Ok(text) = std::fs::read_to_string(self.menu.join(&file)) else { continue };
                    let said = menu_form_factors(&text);
                    if said != crate::model::Controls::default() {
                        declared.entry(package).or_default().menu.join(said);
                    }
                }
            }
            declared
        })
    }

    /// The distribution's AppStream catalog, read the first time it is needed.
    pub fn kinds(&self) -> &crate::appstream::Components {
        self.kinds.get_or_init(|| crate::appstream::Components::load(&self.appstream))
    }

    /// Every package the system's package manager could install, parsed once and
    /// re-read when the database files change (after `pacman -Sy` / `apt update`).
    pub fn packages(&self) -> Arc<Vec<SystemPackage>> {
        let mut fingerprint = self.backend.files();
        // A repository taken out of pacman.conf leaves its list where it was.
        if let Backend::Pacman { conf, .. } = &self.backend {
            if let Ok(meta) = std::fs::metadata(conf) {
                fingerprint.push((conf.clone(), meta.len(), meta.modified().ok()));
            }
        }
        let mut cache = self.cache.lock().unwrap();
        if let Some((seen, packages)) = cache.as_ref() {
            if *seen == fingerprint {
                return packages.clone();
            }
        }
        let packages = Arc::new(self.load(&fingerprint));
        *cache = Some((fingerprint, packages.clone()));
        packages
    }

    /// Repository names that have at least one package, in listing order.
    pub fn repos(&self) -> Vec<String> {
        let mut repos: Vec<String> = Vec::new();
        for package in self.packages().iter() {
            if !repos.iter().any(|known| **known == *package.repo) {
                repos.push(package.repo.to_string());
            }
        }
        repos
    }

    fn find(&self, name: &str) -> Result<SystemPackage> {
        let listed = self.packages().iter().find(|p| p.name == name).cloned();
        listed.or_else(|| self.backend.without_lists(name, &self.platform)).ok_or_else(|| {
            Error::NotFound(format!("None of this system's repositories has a package called “{name}”."))
        })
    }

    fn summary_of(&self, package: &SystemPackage) -> AppSummary {
        let mut summary = self.summary_of_without_lookup(package);
        summary.installed_version = self.installed().get(&package.name).cloned();
        summary
    }

    /// Without reading the installed-package records (callers that list many do it once).
    fn summary_of_without_lookup(&self, package: &SystemPackage) -> AppSummary {
        let mut app = AppSummary {
            project: None,
            id: AppId::new(self.backend.kind(), package.name.clone()),
            name: package.name.clone(),
            // (A repository is no maker: "extra" or "fedora" was read as one. The
            // repository is the package's `origin`.)
            author: String::new(),
            summary: package.summary.clone(),
            popularity: None,
            homepage: package.homepage.to_string(),
            license: (!package.license.is_empty()).then(|| package.license.to_string()),
            categories: Vec::new(),
            game_kind: None,
            version: Some(package.version.clone()),
            install_label: None,
            warning: None,
            origin: Some(package.repo.to_string()),
            installed_version: None,
            installed_size: (package.installed > 0).then_some(package.installed),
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
        };
        // What kind of app it is, as the distribution's catalog files it, and what its
        // makers declare about the devices it is for: in the installed copy's own file
        // where it is installed, else in the catalog.
        crate::categories::map::file_freedesktop(&mut app, self.kinds().categories_of_package(&package.name));
        // (Not read on a desk, where nothing is said of it.)
        let installed = match self.platform.tells_fit() {
            true => self.declared().get(&package.name).copied().unwrap_or_default(),
            false => Installed::default(),
        };
        app.controls = installed.own.unwrap_or_else(|| self.kinds().controls_of_package(&package.name));
        app.controls.join(installed.menu);
        // The age is its makers' own word, for Family mode.
        app.min_age = self.kinds().facts_of_package(&package.name).min_age;
        app.adult = app.min_age.is_some_and(|age| age >= 18);
        app
    }
}

impl Source for SystemRepos {
    fn kind(&self) -> SourceKind {
        self.backend.kind()
    }

    fn installed_names(&self) -> Vec<String> {
        self.installed().keys().cloned().collect()
    }

    fn on_device(&self, key: &str) -> Option<(String, Option<PathBuf>)> {
        // One installed package: its version, and the menu entry that starts it where it
        // has one.
        let version = self.installed().get(key).cloned()?;
        let entry = self.backend.installed_entries(&self.menu).into_iter().find(|(package, _, _)| package == key);
        Some((version, entry.and_then(|(_, _, entry)| entry)))
    }

    fn installed_apps(&self) -> Vec<OnDevice> {
        let offered: std::collections::HashSet<String> = self.packages().iter().map(|p| p.name.clone()).collect();
        self.backend
            .installed_entries(Path::new("/usr/share/applications"))
            .into_iter()
            .map(|(key, name, entry)| OnDevice { offered: offered.contains(&key), key, name, entry })
            .collect()
    }

    /// All that a summary reads (see `ready`).
    fn warm_up(&self) {
        self.packages();
        // The distribution's own catalog: what kind of app each package is.
        self.kinds();
        self.installed();
        if self.platform.tells_fit() {
            self.declared();
        }
    }

    /// Each of those read, and still as it is on disk: a list that was refreshed since is
    /// read again by whoever asks next. (One being read just now is not ready either.)
    fn ready(&self) -> bool {
        let catalog = self.kinds.get().is_some() || !self.appstream.iter().any(|dir| dir.is_dir());
        let listed = || {
            // (A made-up list is there from the start.)
            matches!(self.backend, Backend::Fixed { .. })
                || self
                    .cache
                    .try_lock()
                    .is_ok_and(|cache| cache.as_ref().is_some_and(|(seen, _)| *seen == self.backend.files()))
        };
        let declared = !self.platform.tells_fit() || self.declared.get().is_some();
        catalog && declared && listed() && self.installed_ready()
    }

    fn available_on(&self, platform: &Platform) -> bool {
        let Some(linux) = platform.linux.as_ref().filter(|_| platform.os == Os::Linux) else { return false };
        let has_manager = match self.backend.kind() {
            SourceKind::Pacman => linux.pacman,
            SourceKind::Apt => linux.dpkg,
            // Both use rpm; which one is this system's is a matter of family.
            SourceKind::Zypper => linux.rpm && linux.family == crate::platform::LinuxFamily::Suse,
            SourceKind::Apk => linux.family == crate::platform::LinuxFamily::Alpine,
            SourceKind::Dnf => linux.rpm && linux.family != crate::platform::LinuxFamily::Suse,
            _ => false,
        };
        has_manager && self.backend.exists()
    }

    /// Once the catalog is read, exactly. Before (reading it takes a moment, and this
    /// is asked as a page is drawn), wherever there is one to read, for the kinds a
    /// desktop distribution's catalog holds: on Arch's, food, health, shopping,
    /// sports and whole systems had nothing.
    fn lists_kind(&self, key: &str) -> bool {
        match self.kinds.get() {
            Some(kinds) => kinds.any_in(|filed| crate::categories::map::freedesktop_holds(filed, key, None)),
            None => {
                !matches!(key, "food" | "health" | "shopping" | "scores" | "systems")
                    && self.appstream.iter().any(|dir| dir.is_dir())
            }
        }
    }

    /// The packages the distribution's own catalog files under this kind, read from
    /// disk: no request is made.
    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        let names = self.kinds().packages_in(|filed| crate::categories::map::freedesktop_holds(filed, key, game));
        if names.is_empty() {
            return None;
        }
        let packages = self.packages();
        let by_name: std::collections::HashMap<&str, &SystemPackage> =
            packages.iter().map(|package| (package.name.as_str(), package)).collect();
        let installed = self.installed();
        let apps: Vec<AppSummary> = names
            .into_iter()
            .filter_map(|name| by_name.get(name))
            .take(limit)
            .map(|package| {
                let mut app = self.summary_of_without_lookup(package);
                app.installed_version = installed.get(&package.name).cloned();
                app
            })
            .collect();
        (!apps.is_empty()).then(|| super::Browsed { order: "The system's packages, A to Z".to_string(), apps })
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.iter().map(String::len).sum::<usize>() < 2 {
            return Ok(Vec::new());
        }
        let whole = words.join(" ");
        // Or by the name a package of it would have: Arch's "7zip" for "7-Zip", its
        // "nodejs" for "Node.js".
        let spelled = super::package_spellings(query);
        let packages = self.packages();
        // There is no popularity to rank by, so rank by how well the name fits.
        let mut hits: Vec<(u8, &SystemPackage)> = packages
            .iter()
            .filter_map(|p| {
                let name = p.name.to_lowercase();
                let rank = if name == whole || name == words.join("-") || spelled.contains(&name) {
                    0
                } else if words.iter().all(|w| name.starts_with(w.as_str())) {
                    1
                } else if words.iter().all(|w| name.contains(w.as_str())) {
                    2
                } else {
                    let summary = p.summary.to_lowercase();
                    if words.iter().all(|w| name.contains(w.as_str()) || summary.contains(w.as_str())) {
                        3
                    } else {
                        return None;
                    }
                };
                // An exact name is what was asked for, whatever kind of package it is.
                let rank = if rank > 0 && is_supporting_package(&p.name) { rank + 4 } else { rank };
                Some((rank, p))
            })
            .collect();
        hits.sort_by(|a, b| {
            a.0.cmp(&b.0).then_with(|| a.1.name.len().cmp(&b.1.name.len())).then_with(|| a.1.name.cmp(&b.1.name))
        });
        let installed = self.installed();
        Ok(hits
            .into_iter()
            .take(limit)
            .map(|(_, p)| {
                let mut summary = self.summary_of_without_lookup(p);
                summary.installed_version = installed.get(&p.name).cloned();
                summary
            })
            .collect())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        if !valid_key(self.backend.kind(), key) {
            return Err(Error::NotFound(format!("“{key}” is not a package name.")));
        }
        let mut app = self.summary_of(&self.find(key)?);
        // (Not in lists: there, makers and addresses are what says that two are one app.)
        let facts = self.kinds().facts_of_package(key);
        (app.author, app.links) = (facts.developer, facts.links);
        Ok(app)
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        let about = self.whole(key).map(|app| app.description.clone());
        Ok(about.filter(|text| !text.is_empty()))
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        self.whole(key).map(|app| app.screenshots.clone()).unwrap_or_default()
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let package = self.find(key)?;
        let manager = match self.backend.kind() {
            SourceKind::Pacman => "pacman",
            SourceKind::Dnf => "dnf",
            SourceKind::Zypper => "zypper",
            SourceKind::Apk => "apk",
            _ => "apt",
        };
        // What its makers wrote of this version, where the catalog knows it already.
        let own = self.whole(key).and_then(|app| {
            let version = app.versions.iter().find(|one| same_version(&package.version, &one.version))?;
            Some(version.notes.clone()).filter(|notes| !notes.is_empty())
        });
        let mut notes = own.map(|notes| notes + "\n\n").unwrap_or_default();
        notes += &format!(
            "From the “{}” repository configured on this system. Installed and updated by {manager}.",
            package.repo
        );
        if !package.homepage.is_empty() {
            notes.push_str(&format!("\nUpstream: {}", package.homepage));
        }
        Ok(vec![Release {
            version: package.version.clone(),
            published: package.built.clone(),
            prerelease: false,
            downloads: None,
            notes,
            assets: vec![Asset {
                name: format!("{} ({})", package.name, package.repo),
                size: package.size,
                url: String::new(),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::RepoPackage,
                    os: TargetOs::Known(Os::Linux),
                    arch: arch_of(&package.arch),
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

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::RepoPackage.label())
    }

    fn origins(&self) -> Vec<String> {
        self.repos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_entry_says_which_devices_its_app_is_for() {
        let phone = menu_form_factors("[Desktop Entry]\nName=Calls\nX-Purism-FormFactor=Workstation;Mobile;\n");
        assert!(phone.touch && !phone.remote);
        let kde = menu_form_factors("[Desktop Entry]\nName=KClock\nX-KDE-FormFactor=desktop;tablet;handset;\n");
        assert!(kde.touch);
        let tv = menu_form_factors("[Desktop Entry]\nName=Aura\nX-KDE-FormFactors=mediacenter\n");
        assert!(tv.remote && !tv.touch);
        assert_eq!(
            menu_form_factors("[Desktop Entry]\nName=Gimp\nX-Purism-FormFactor=Workstation;\n"),
            crate::model::Controls::default(),
            "a desk app says nothing more than nothing"
        );
        assert_eq!(
            menu_form_factors("[Desktop Entry]\nName=X\n\n[Desktop Action new]\nX-Purism-FormFactor=Mobile;\n"),
            crate::model::Controls::default(),
            "an action's keys are not the app's"
        );
    }

    #[test]
    fn what_an_installed_app_declares_in_its_own_file_is_read() {
        let dir = std::env::temp_dir().join(format!("bilby-metainfo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let metainfo = dir.join("metainfo");
        std::fs::create_dir_all(&metainfo).unwrap();
        // apk's record of what is installed: each package's folders (F:) and files (R:).
        std::fs::write(
            dir.join("installed"),
            "P:gnome-calls\nV:48.1-r0\nF:usr/bin\nR:gnome-calls\nF:usr/share/metainfo\nR:org.gnome.Calls.metainfo.xml\n\n\
             P:gimp\nV:3.0.4-r0\nF:usr/share/metainfo\nR:org.gimp.GIMP.appdata.xml\n\n\
             P:gnome-software-plugin-flatpak\nV:48.1-r0\nF:usr/share/metainfo\nR:org.gnome.Software.Plugin.Flatpak.metainfo.xml\n\n\
             P:gnome-weather\nV:48.0-r0\nF:usr/share/metainfo\nR:org.gnome.Weather.metainfo.xml\n\
             F:usr/share/applications\nR:org.gnome.Weather.desktop\n\n",
        )
        .unwrap();
        std::fs::write(
            metainfo.join("org.gnome.Calls.metainfo.xml"),
            "<?xml version=\"1.0\"?>\n<component type=\"desktop-application\"><id>org.gnome.Calls</id>\
             <requires><display_length compare=\"ge\">360</display_length></requires>\
             <recommends><control>touch</control></recommends></component>",
        )
        .unwrap();
        std::fs::write(
            metainfo.join("org.gimp.GIMP.appdata.xml"),
            "<component type=\"desktop\"><id>org.gimp.GIMP</id>\
             <requires><control>pointing</control><control>keyboard</control></requires></component>",
        )
        .unwrap();
        // An add-on is no app; one that declares nothing is left out.
        std::fs::write(
            metainfo.join("org.gnome.Software.Plugin.Flatpak.metainfo.xml"),
            "<component type=\"addon\"><id>x</id><requires><control>touch</control></requires></component>",
        )
        .unwrap();
        std::fs::write(
            metainfo.join("org.gnome.Weather.metainfo.xml"),
            "<component type=\"desktop-application\"><id>org.gnome.Weather</id></component>",
        )
        .unwrap();

        let menu = dir.join("applications");
        std::fs::create_dir_all(&menu).unwrap();
        std::fs::write(
            menu.join("org.gnome.Weather.desktop"),
            "[Desktop Entry]\nName=Weather\nX-Purism-FormFactor=Workstation;Mobile;\n",
        )
        .unwrap();
        let repos = SystemRepos::new(
            Backend::Apk { cache_dir: dir.join("cache"), installed: dir.join("installed") },
            Platform::preset("linux-x64-arch").unwrap(),
        )
        .with_appstream(vec![dir.join("no-catalog")])
        .with_metainfo(metainfo)
        .with_menu(menu);
        let declared = repos.declared();
        assert!(declared["gnome-calls"].own.unwrap().touch, "a phone app, by its own word");
        assert!(declared["gimp"].own.unwrap().needs_mouse, "needs a mouse and a keyboard");
        assert!(!declared.contains_key("gnome-software-plugin-flatpak"));
        let weather = declared["gnome-weather"];
        assert!(weather.own.is_none(), "its AppStream file declares nothing");
        assert!(weather.menu.touch, "its menu entry says it is for phones too");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A new Ubuntu has never fetched its package lists. What other apps cannot do without
    /// is offered all the same; what may not be there is not made up.
    #[test]
    fn what_apps_need_is_offered_where_no_lists_were_fetched_yet() {
        let dir = std::env::temp_dir().join(format!("fetch-listless-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("lists")).unwrap();
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let backend =
            |lists: &str| Backend::Apt { lists_dir: dir.join(lists), status: dir.join("status"), etc: dir.join("etc") };
        let repos = SystemRepos::new(backend("lists"), platform.clone());
        assert!(repos.available_on(&platform));
        assert_eq!(repos.summary("flatpak").unwrap().id.to_string(), "apt:flatpak");
        assert_eq!(repos.summary("podman").unwrap().id.to_string(), "apt:podman");
        let asset = &repos.releases("flatpak").unwrap()[0].assets[0];
        assert!(asset.name.starts_with("flatpak ("), "{}", asset.name);
        assert!(repos.summary("vlc").is_err());
        assert!(repos.search("flatpak", 5).unwrap().is_empty());
        assert!(!SystemRepos::new(backend("gone"), platform.clone()).available_on(&platform), "no apt here");
        // Once there are lists, they alone say what there is.
        std::fs::write(
            dir.join("lists/x_main_binary-amd64_Packages"),
            "Package: vlc\nVersion: 3\nArchitecture: amd64\n\n",
        )
        .unwrap();
        assert!(repos.summary("vlc").is_ok() && repos.summary("flatpak").is_err());
        // postmarketOS's, the same way.
        let mut phone = Platform::preset("linux-x64-debian").unwrap();
        phone.linux.as_mut().unwrap().family = crate::platform::LinuxFamily::Alpine;
        std::fs::create_dir_all(dir.join("apk")).unwrap();
        let apk = |cache: &str| {
            SystemRepos::new(
                Backend::Apk { cache_dir: dir.join(cache), installed: dir.join("installed") },
                phone.clone(),
            )
        };
        assert!(apk("apk").available_on(&phone) && !apk("gone").available_on(&phone));
        assert_eq!(apk("apk").summary("flatpak").unwrap().id.to_string(), "apk:flatpak");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Put a script there to be started. Another process writes it: held open for writing by
    /// this one, it could be in the hands of a program another test starts just then, and
    /// Linux starts nothing that is ("Text file busy").
    #[cfg(unix)]
    fn a_program(path: &Path, script: &str) {
        let write = "printf %s \"$1\" > \"$0\" && chmod 755 \"$0\"";
        let written = std::process::Command::new("sh").arg("-c").arg(write).arg(path).arg(script).status();
        assert!(written.unwrap().success());
    }

    /// A file that two packages hold (a library's 32-bit and 64-bit one) does not shift
    /// what the files after it are said to belong to.
    #[cfg(unix)]
    #[test]
    fn rpm_files_go_to_their_own_packages_where_two_hold_one() {
        let dir = std::env::temp_dir().join(format!("fetch-rpm-owners-{}", std::process::id()));
        let folder = dir.join("metainfo");
        std::fs::create_dir_all(&folder).unwrap();
        for file in ["a.codec.xml", "b.phone.xml", "c.desk.xml", "d.own.xml"] {
            std::fs::write(folder.join(file), "").unwrap();
        }
        let rpm = dir.join("rpm");
        let script = "#!/bin/sh\nif [ \"$1\" = -qf ]; then\n\
            printf 'codec\\ncodec\\nphone\\ndesk\\nfile d.own.xml is not owned by any package\\n'\nelse\n\
            for p in codec codec phone desk; do case $p in codec) f=a.codec;; phone) f=b.phone;; desk) f=c.desk;; esac\n\
            printf '/usr/bin/%s\\t%s\\n/usr/share/metainfo/%s.xml\\t%s\\n' $p $p $f $p; done\nfi\n";
        a_program(&rpm, script);
        let backend = Backend::Zypper { raw_dir: dir.join("raw"), rpm };
        let mut owners = backend.owners("usr/share/metainfo", ".xml", &folder);
        owners.sort();
        let owned = |file: &str, package: &str| (file.to_string(), package.to_string());
        assert_eq!(owners, [owned("a.codec.xml", "codec"), owned("b.phone.xml", "phone"), owned("c.desk.xml", "desk")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What rpm says is installed carries the epoch where a package has one, as the
    /// repositories' lists do: an up-to-date vlc is not "out of date".
    #[cfg(unix)]
    #[test]
    fn rpm_names_the_epoch_as_the_repositories_do() {
        let dir = std::env::temp_dir().join(format!("bilby-rpm-epoch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rpm = dir.join("rpm");
        a_program(&rpm, "#!/bin/sh\nprintf 'vlc\\t1:3.0.24-3.fc45\\nbash\\t0:5.2.37-1.fc45\\n'\n");
        let installed = rpm_installed(&rpm);
        assert_eq!(installed["vlc"], "1:3.0.24-3.fc45");
        assert_eq!(installed["bash"], "5.2.37-1.fc45");
        assert_eq!(crate::version::compare_rpm(&installed["vlc"], "1:3.0.24-3.fc45"), std::cmp::Ordering::Equal);
        let _ = std::fs::remove_dir_all(&dir);
    }
    use std::io::Write;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bilby-sysrepo-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn desc(name: &str, version: &str, summary: &str, arch: &str) -> String {
        format!(
            "%FILENAME%\n{name}-{version}-{arch}.pkg.tar.zst\n\n%NAME%\n{name}\n\n%BASE%\n{name}\n\n%VERSION%\n{version}\n\n%DESC%\n{summary}\n\n%CSIZE%\n1048576\n\n%ISIZE%\n4194304\n\n%SHA256SUM%\nabc\n\n%URL%\nhttps://example.invalid/{name}\n\n%LICENSE%\nMIT\nApache-2.0\n\n%ARCH%\n{arch}\n\n%BUILDDATE%\n1700000000\n\n%PACKAGER%\nSomeone <someone@example.invalid>\n\n%DEPENDS%\nglibc\ngcc-libs\n\n"
        )
    }

    /// A tar of `name-version/desc` entries, as `repo-add` produces.
    fn tarball(packages: &[(&str, &str, &str, &str)]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        for (name, version, summary, arch) in packages {
            let body = desc(name, version, summary, arch);
            let mut dir_header = tar::Header::new_gnu();
            dir_header.set_entry_type(tar::EntryType::Directory);
            dir_header.set_size(0);
            dir_header.set_mode(0o755);
            builder.append_data(&mut dir_header, format!("{name}-{version}/"), std::io::empty()).unwrap();
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o644);
            builder.append_data(&mut header, format!("{name}-{version}/desc"), body.as_bytes()).unwrap();
        }
        builder.into_inner().unwrap()
    }

    fn gz(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    fn arch_system(tag: &str, conf: &str, dbs: &[(&str, Vec<u8>)]) -> SystemRepos {
        let d = dir(tag);
        for (repo, bytes) in dbs {
            std::fs::write(d.join(format!("{repo}.db")), bytes).unwrap();
            // The companion file-list database must be ignored.
            std::fs::write(d.join(format!("{repo}.files")), b"not a database").unwrap();
        }
        std::fs::write(d.join("pacman.conf"), conf).unwrap();
        SystemRepos::new(
            Backend::Pacman {
                sync_dir: d.clone(),
                conf: d.join("pacman.conf"),
                local_dir: d.join("local"),
                off_dir: None,
            },
            Platform::preset("linux-x64-arch").unwrap(),
        )
    }

    const CACHY_CONF: &str = "[options]\nArchitecture = x86_64 x86_64_v3\n\n[cachyos-v3]\nInclude = /etc/pacman.d/cachyos-v3-mirrorlist\n\n[cachyos-core-v3]\nInclude = /etc/pacman.d/cachyos-v3-mirrorlist\n\n[cachyos]\nInclude = /etc/pacman.d/cachyos-mirrorlist\n\n[core]\nInclude = /etc/pacman.d/mirrorlist\n\n[extra]\nInclude = /etc/pacman.d/mirrorlist\n";

    /// One tar of these files, as apk writes each part of an index.
    fn tar_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        for (name, body) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o644);
            builder.append_data(&mut header, name, body.as_bytes()).unwrap();
        }
        builder.into_inner().unwrap()
    }

    const APKINDEX: &str = "C:Q1abc=\nP:mines\nV:4.0.1-r0\nA:x86_64\nS:812345\nI:2345678\nT:Classic mine sweeping game\nU:https://apps.gnome.org/Mines\nL:GPL-3.0-or-later\no:gnome-mines\nt:1765000000\n\nC:Q1def=\nP:htop\nV:3.4.1-r1\nA:x86_64\nT:Interactive process viewer\nU:https://htop.dev/\nL:GPL-2.0-or-later\n\nP:htop\nV:3.4.0-r0\nA:x86_64\nT:Interactive process viewer\n\nP:htop-doc\nV:3.4.1-r1\nA:noarch\nT:Interactive process viewer (documentation)\n\nP:htop-themes\nV:1.0-r0\nA:noarch\nT:Colour themes for htop\n\nP:armonly\nV:1.0-r0\nA:aarch64\nT:Built for ARM only\n\n";

    #[test]
    fn apk_indexes_and_what_apk_installed_are_read_as_alpine_writes_them() {
        let d = dir("apk");
        // Two gzip streams: the signature's tar, then the index's.
        let mut index = gz(&tar_of(&[(".SIGN.RSA.alpine-devel@lists.alpinelinux.org-6165ee59.rsa.pub", "sig")]));
        index.extend(gz(&tar_of(&[("DESCRIPTION", "v3.23.0-206-g0123abcd"), ("APKINDEX", APKINDEX)])));
        std::fs::write(d.join("APKINDEX.0a1b2c3d.tar.gz"), &index).unwrap();
        std::fs::write(d.join("installed"), "C:Q1x=\nP:mines\nV:4.0.0-r0\nA:x86_64\nF:usr/bin\nR:gnome-mines\nF:usr/share/applications\nR:org.gnome.Mines.desktop\n\nP:musl\nV:1.2.5-r10\nF:lib\nR:ld-musl-x86_64.so.1\n\n").unwrap();
        let menu = d.join("applications");
        std::fs::create_dir_all(&menu).unwrap();
        std::fs::write(
            menu.join("org.gnome.Mines.desktop"),
            "[Desktop Entry]\nType=Application\nName=Mines\nExec=gnome-mines\n",
        )
        .unwrap();
        let backend = Backend::Apk { cache_dir: d.clone(), installed: d.join("installed") };
        let platform = Platform::preset("linux-x64-alpine").unwrap();
        let packages = backend.load(&platform);
        let names: Vec<&str> = packages.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            ["htop", "htop-themes", "mines"],
            "not what is built for another processor, nor htop's manual"
        );
        let htop = packages.iter().find(|p| p.name == "htop").unwrap();
        assert_eq!(htop.version, "3.4.1-r1", "the newer of the two");
        assert_eq!(&*htop.repo, "apk", "not the repository's version as its name");
        let mines = packages.iter().find(|p| p.name == "mines").unwrap();
        assert_eq!((mines.size, mines.installed, &*mines.license), (812345, 2345678, "GPL-3.0-or-later"));
        assert_eq!(packages.iter().find(|p| p.name == "htop-themes").unwrap().arch.as_ref(), "any");
        assert_eq!(backend.installed().get("mines").map(String::as_str), Some("4.0.0-r0"));
        let apps = backend.installed_entries(&menu);
        assert_eq!(apps.len(), 1, "{apps:?}");
        assert_eq!((apps[0].0.as_str(), apps[0].1.as_str()), ("mines", "Mines"));
        let repos = SystemRepos::new(backend, platform.clone());
        assert!(repos.available_on(&platform));
        assert!(!repos.available_on(&Platform::preset("linux-x64-debian").unwrap()));
        let plan = crate::plan::plan(
            &repos.releases("htop").unwrap()[0].assets[0],
            repos.releases("htop").unwrap()[0].assets[0].info.as_ref().unwrap(),
            &platform,
        );
        assert_eq!(plan.command.as_deref(), Some("sudo apk add --no-interactive htop"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn multilib_switched_off_is_listed_from_the_mirror_it_names() {
        let off = "[core]\nInclude = /etc/pacman.d/mirrorlist\n\n#[multilib]\n#Include = /etc/pacman.d/mirrorlist\n";
        assert!(multilib_off(off));
        assert!(!multilib_off(&off.replace("#[multilib]\n#Include", "[multilib]\nInclude")));
        assert!(!multilib_off("[core]\n"), "not on a system that has no multilib at all (not x86_64)");
        let mirrors = |path: &str| {
            (path == "/etc/pacman.d/mirrorlist")
                .then(|| "## Worldwide\n#Server = https://old.example/$repo/os/$arch\nServer = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n".to_string())
        };
        assert_eq!(
            multilib_list_address(off, &mirrors).as_deref(),
            Some("https://geo.mirror.pkgbuild.com/multilib/os/x86_64/multilib.db")
        );
        // Read beside the system's own lists, as multilib, while it is off.
        let d = dir("multilib-off");
        let offdir = d.join("off");
        std::fs::create_dir_all(&offdir).unwrap();
        std::fs::write(
            offdir.join("multilib.db"),
            gz(&tarball(&[("steam", "1.0.0.87-3", "Valve's digital software delivery system", "x86_64")])),
        )
        .unwrap();
        std::fs::write(
            d.join("core.db"),
            gz(&tarball(&[("pacman", "7.0.0-1", "A library-based package manager", "x86_64")])),
        )
        .unwrap();
        std::fs::write(d.join("pacman.conf"), off).unwrap();
        let backend = Backend::Pacman {
            sync_dir: d.clone(),
            conf: d.join("pacman.conf"),
            local_dir: d.join("local"),
            off_dir: Some(offdir),
        };
        let packages = backend.load(&Platform::preset("linux-x64-arch").unwrap());
        let steam = packages.iter().find(|p| p.name == "steam").expect("multilib's Steam is listed");
        assert_eq!(&*steam.repo, "multilib");
        // Once it is on, pacman's own copy is what counts: the store's is not read.
        std::fs::write(d.join("pacman.conf"), off.replace("#[multilib]\n#Include", "[multilib]\nInclude")).unwrap();
        assert!(backend.load(&Platform::preset("linux-x64-arch").unwrap()).iter().all(|p| p.name != "steam"));
        assert_eq!(
            crate::compat::fix_for(crate::compat::NO_MULTILIB),
            Some(crate::told::Action::TurnOn(crate::told::Switched::Multilib))
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_desc_file_is_understood() {
        let p = parse_pacman_desc(&desc("ripgrep", "14.1.1-1", "A search tool", "x86_64"), "extra").unwrap();
        assert_eq!(
            p,
            SystemPackage {
                name: "ripgrep".into(),
                version: "14.1.1-1".into(),
                summary: "A search tool".into(),
                repo: "extra".into(),
                arch: "x86_64".into(),
                homepage: "https://example.invalid/ripgrep".into(),
                license: "MIT, Apache-2.0".into(),
                size: 1_048_576,
                installed: 4_194_304,
                built: "2023-11-14".into(),
            }
        );
        assert!(parse_pacman_desc("%NAME%\nx\n", "r").is_none(), "no version, no package");
        assert!(parse_pacman_desc("", "r").is_none());
        assert!(parse_pacman_desc("garbage\n%%\n%NAME%", "r").is_none());
    }

    #[test]
    fn repositories_are_read_in_pacman_conf_order() {
        assert_eq!(pacman_repo_order(CACHY_CONF), ["cachyos-v3", "cachyos-core-v3", "cachyos", "core", "extra"]);
        assert_eq!(pacman_repo_order("# [commented]\n  [core]  \n[extra]\n"), ["core", "extra"]);
    }

    #[test]
    #[cfg(unix)]
    fn a_repository_taken_out_of_pacmans_settings_offers_nothing() {
        let one = |name: &str| tarball(&[(name, "1-1", "An app", "x86_64")]);
        let lists = [("core", one("kept")), ("gone", one("gone-app")), ("mine", one("mine-app"))];
        let names = |repos: &SystemRepos| -> Vec<String> {
            repos.packages().iter().map(|package| package.name.clone()).collect()
        };
        let repos = arch_system("left-behind", "[core]\nServer = https://example.org\n", &lists);
        assert_eq!(names(&repos), ["kept"]);
        // One the settings bring in from a file of its own is in use, also as soon as it is.
        let d = std::env::temp_dir().join("crumpet-left-behind-conf");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("mine.conf"), "[mine]\nServer = https://example.org\n").unwrap();
        let conf = format!("[core]\nServer = https://example.org\nInclude = {}/*.conf\n", d.display());
        let Backend::Pacman { conf: file, .. } = &repos.backend else { unreachable!() };
        std::fs::write(file, &conf).unwrap();
        assert_eq!(names(&repos), ["kept", "mine-app"]);
        // One that names a file that is not there: every list counts, as before.
        std::fs::write(file, format!("{conf}Include = {}/not-there\n", d.display())).unwrap();
        assert_eq!(names(&repos).len(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cachyos_and_arch_repositories_side_by_side() {
        let repos = arch_system(
            "cachy",
            CACHY_CONF,
            &[
                // Written to disk in a different order than pacman.conf, and with mixed
                // compression, to make sure neither matters.
                (
                    "extra",
                    gz(&tarball(&[
                        ("firefox", "131.0-1", "Web browser", "x86_64"),
                        ("ripgrep", "14.1.1-1", "A search tool", "x86_64"),
                    ])),
                ),
                (
                    "core",
                    tarball(&[
                        ("linux", "6.11.1-1", "The Linux kernel", "x86_64"),
                        ("bash", "5.2-1", "The GNU shell", "x86_64"),
                    ]),
                ),
                (
                    "cachyos",
                    gz(&tarball(&[
                        ("linux-cachyos", "6.11.2-1", "Linux kernel with CachyOS patches", "x86_64"),
                        ("paru", "2.0.4-1", "AUR helper", "x86_64"),
                    ])),
                ),
                (
                    "cachyos-v3",
                    gz(&tarball(&[
                        ("firefox", "131.0-1.1", "Web browser", "x86_64_v3"),
                        ("fonts-any", "1-1", "Fonts", "any"),
                    ])),
                ),
            ],
        );
        assert!(repos.available_on(&Platform::preset("linux-x64-arch").unwrap()));
        assert!(!repos.available_on(&Platform::preset("linux-x64-debian").unwrap()));
        assert!(!repos.available_on(&Platform::preset("windows-x64").unwrap()));
        assert_eq!(repos.repos(), ["cachyos-v3", "cachyos", "core", "extra"]);

        // firefox exists in cachyos-v3 and extra; pacman would take the first, so do we.
        let firefox = repos.summary("firefox").unwrap();
        assert_eq!(firefox.origin.as_deref(), Some("cachyos-v3"));
        assert_eq!(firefox.version.as_deref(), Some("131.0-1.1"));
        assert_eq!(firefox.id.to_string(), "pacman:firefox");

        let names = |q: &str| -> Vec<String> { repos.search(q, 10).unwrap().into_iter().map(|a| a.name).collect() };
        assert_eq!(names("linux"), ["linux", "linux-cachyos"], "exact name first");
        assert_eq!(names("kernel"), ["linux", "linux-cachyos"], "descriptions are searched");
        assert_eq!(names("cachyos"), ["linux-cachyos"]);
        assert_eq!(names("fire"), ["firefox"]);
        assert!(names("x").is_empty());
        assert!(names("no-such-thing").is_empty());

        let release = &repos.releases("linux-cachyos").unwrap()[0];
        assert_eq!(release.version, "6.11.2-1");
        assert_eq!(release.published, "2023-11-14");
        assert_eq!(release.assets[0].name, "linux-cachyos (cachyos)");
        assert_eq!(release.assets[0].size, 1_048_576);
        assert!(release.notes.contains("“cachyos” repository"));
        assert!(matches!(repos.summary("nope"), Err(Error::NotFound(_))));
        assert!(repos.summary("../etc").is_err());
    }

    #[test]
    fn rpm_package_lists_are_read_as_fedora_and_opensuse_write_them() {
        // Both samples are cut from the real lists of Fedora 45 and openSUSE Tumbleweed.
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures");
        let suse = read_rpm_primary(&fixtures.join("rpm_primary.xml"), "repo-oss").unwrap();
        let names: Vec<&str> = suse.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["0ad", "ripgrep", "vlc", "yast2-trans-af"]);
        let ripgrep = &suse[1];
        assert_eq!((&*ripgrep.arch, &*ripgrep.repo), ("x86_64", "repo-oss"));
        assert!(ripgrep.version.starts_with("15.") && ripgrep.size > 1_000_000 && ripgrep.built.len() == 10);
        assert!(!ripgrep.summary.is_empty() && ripgrep.homepage.starts_with("https://"));
        assert_eq!(&*suse[3].arch, "any", "noarch packages run everywhere");

        let fedora = parse_dnf_list(&std::fs::read_to_string(fixtures.join("dnf_list.tsv")).unwrap());
        let vlc = fedora.iter().find(|p| p.name == "vlc").unwrap();
        assert_eq!(vlc.version, "1:3.0.24-3.fc45", "the epoch is kept: it decides which version is newer");
        assert_eq!((&*vlc.repo, &*vlc.homepage), ("fedora", "https://www.videolan.org"));
        assert!(parse_dnf_list("not a package line\n\n").is_empty());

        // Each family's source appears only on its own systems.
        let on = |backend: Backend, preset: &str| {
            let platform = Platform::preset(preset).unwrap();
            let fixed = Backend::Fixed { kind: backend.kind(), packages: vec![], installed: vec![] };
            SystemRepos::new(fixed, platform.clone()).available_on(&platform)
        };
        assert!(on(Backend::system_dnf(), "linux-x64-fedora"));
        assert!(!on(Backend::system_dnf(), "linux-x64-debian") && !on(Backend::system_zypper(), "linux-x64-fedora"));
    }

    /// A fresh Fedora: dnf has no lists yet, so it is asked again without `-C`, and
    /// fetches them into the person's own cache. Its source is there all the same.
    #[test]
    #[cfg(unix)]
    fn dnf_is_asked_to_fetch_its_lists_where_it_has_none_yet() {
        let root = std::env::temp_dir().join(format!("bilby-dnf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let dnf = root.join("dnf");
        let line = "vlc\t1:3.0.24-3.fc45\tx86_64\tfedora\t1000\tGPLv2\thttps://www.videolan.org\tA player";
        a_program(&dnf, &format!("#!/bin/sh\ncase \"$*\" in *-C*) exit 0 ;; esac\nprintf '{line}\\n'\n"));
        let backend = Backend::Dnf { dnf: dnf.clone(), rpm: "rpm".into(), cache_dirs: vec![root.join("nothing")] };
        assert!(backend.exists(), "no lists yet, but dnf is there");
        let found = dnf_available(&dnf, &Platform::preset("linux-x64-fedora").unwrap());
        assert_eq!(found.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["vlc"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_apps_page_is_filled_from_what_the_system_keeps_on_disk() {
        let catalog = r#"<components version="1.0" origin="archlinux-extra" media_baseurl="https://media.example/a">
  <component type="desktop-application"><id>org.example.Kettle</id><pkgname>kettle</pkgname><name>Kettle</name>
    <description><p>Boils water.</p></description><description xml:lang="de"><p>Kocht Wasser.</p></description>
    <developer id="t"><name>The Tea People</name></developer>
    <url type="donation">https://tea.example/give</url><url type="vcs-browser">https://github.com/tea/kettle</url>
    <screenshots><screenshot><image type="source">shots/one.png</image></screenshot></screenshots>
    <releases><release version="2.0" timestamp="1748736000"><description><p>Hotter.</p></description></release></releases>
    <content_rating type="oars-1.1"><content_attribute id="violence-bloodshed">intense</content_attribute></content_rating>
  </component></components>"#;
        let db = tarball(&[
            ("kettle", "1:2.0-3", "Boils", "x86_64"),
            ("cup", "1.0-1", "Holds", "x86_64"),
            ("spoon", "1.0-1", "Stirs", "x86_64"),
        ]);
        let language = Arc::new(std::sync::RwLock::new("en".to_string()));
        let here = dir("on-disk-catalog");
        std::fs::create_dir_all(here.join("xml")).unwrap();
        std::fs::write(here.join("xml/extra.xml"), catalog).unwrap();
        let repos = arch_system("on-disk", "[extra]\n", &[("extra", gz(&db))])
            .with_appstream(vec![here.join("xml")])
            .speaking(language.clone());
        assert_eq!(repos.about("kettle").unwrap().as_deref(), Some("Boils water."));
        assert_eq!(repos.pictures("kettle"), ["https://media.example/a/shots/one.png"]);
        let page = repos.summary("kettle").unwrap();
        assert_eq!((page.author.as_str(), page.min_age, page.adult), ("The Tea People", Some(18), true));
        assert!(page.links.contains(&("donate", "https://tea.example/give".to_string())));
        let notes = &repos.releases("kettle").unwrap()[0].notes;
        assert!(notes.starts_with("Hotter.\n\nFrom the “extra” repository"), "{notes}");
        // Its age in lists too, for Family mode; its makers and addresses not, by which
        // two entries are taken for one app.
        let hit = repos.search("kettle", 5).unwrap().remove(0);
        assert_eq!((hit.min_age, hit.adult, hit.author.as_str(), hit.links.len()), (Some(18), true, "", 0));
        // In the language that is chosen now, not the one that was.
        *language.write().unwrap() = "de".to_string();
        assert_eq!(repos.about("kettle").unwrap().as_deref(), Some("Kocht Wasser."));
        // What the catalog does not have is not made up.
        assert_eq!(repos.about("cup").unwrap(), None);
        assert!(repos.pictures("cup").is_empty());
        assert!(repos.releases("cup").unwrap()[0].notes.starts_with("From the"));
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn a_packages_version_is_told_from_its_makers() {
        for (package, made) in [("1:3.0.4-6+deb13u1", "3.0.4"), ("2.0-3", "v2.0"), ("3.0.4+dfsg-1", "3.0.4")] {
            assert!(same_version(package, made), "{package} {made}");
        }
        for (package, made) in [("3.0.41-1", "3.0.4"), ("3.0.4~rc1-1", "3.0.4"), ("3.0-1", "3.0.1"), ("1-1", "")] {
            assert!(!same_version(package, made), "{package} {made}");
        }
    }

    #[test]
    fn installed_pacman_packages_are_recognised() {
        let repos = arch_system(
            "installed",
            "[extra]\n",
            &[(
                "extra",
                tarball(&[
                    ("xdg-desktop-portal-gtk", "1.15.1-1", "Portal", "x86_64"),
                    ("ripgrep", "14.1.1-1", "Search", "x86_64"),
                ]),
            )],
        );
        let Backend::Pacman { local_dir, .. } = &repos.backend else { unreachable!() };
        // Names with dashes, and an epoch in the version.
        std::fs::create_dir_all(local_dir.join("xdg-desktop-portal-gtk-1.15.0-2")).unwrap();
        // An epoch puts a colon in the directory name, which Windows cannot create
        // (and where pacman does not exist anyway).
        #[cfg(not(windows))]
        {
            std::fs::create_dir_all(local_dir.join("something-else-1:2.0-1")).unwrap();
            assert_eq!(repos.backend.installed().get("something-else").map(String::as_str), Some("1:2.0-1"));
        }
        std::fs::write(local_dir.join("ALPM_DB_VERSION"), "9").unwrap();
        assert_eq!(repos.summary("xdg-desktop-portal-gtk").unwrap().installed_version.as_deref(), Some("1.15.0-2"));
        assert_eq!(repos.summary("ripgrep").unwrap().installed_version, None);
    }

    #[test]
    fn applications_are_listed_before_their_libraries() {
        let repos = arch_system(
            "ranking",
            "[extra]\n",
            &[(
                "extra",
                tarball(&[
                    ("libtexteditor", "1-1", "text editor library", "x86_64"),
                    ("texteditor-dev", "1-1", "text editor headers", "x86_64"),
                    ("texteditor-docs", "1-1", "text editor manual", "x86_64"),
                    ("gnome-text-editor", "46-1", "simple text editor", "x86_64"),
                    ("libreoffice-fresh", "24-1", "office suite with a text editor", "x86_64"),
                    ("python3-editor", "1-1", "text editor bindings", "x86_64"),
                ]),
            )],
        );
        let names: Vec<String> = repos.search("text editor", 10).unwrap().into_iter().map(|a| a.name).collect();
        assert_eq!(&names[..2], ["gnome-text-editor", "libreoffice-fresh"], "{names:?}");
        assert_eq!(names.len(), 6, "supporting packages are still there, after the applications");
        // Asking for a library by its exact name still puts it first.
        assert_eq!(repos.search("libtexteditor", 10).unwrap()[0].name, "libtexteditor");
        // Seen on a real Debian: a search for a browser listed its language packs first.
        for part in ["firefox-esr-l10n-af", "vlc-plugin-qt", "libreoffice-help-en-gb", "thunderbird-locale-de"] {
            assert!(is_supporting_package(part), "{part}");
        }
        for app in ["firefox-esr", "vlc", "plugin-manager", "help2man", "localepurge"] {
            assert!(!is_supporting_package(app), "{app}");
        }
    }

    #[test]
    fn optimised_architectures_count_as_x86_64() {
        for arch in ["x86_64", "x86_64_v3", "x86_64_v4", "znver4", "amd64"] {
            assert_eq!(arch_of(arch), TargetArch::One(Arch::X86_64), "{arch}");
        }
        assert_eq!(arch_of("any"), TargetArch::Any);
        assert_eq!(arch_of("all"), TargetArch::Any);
        assert_eq!(arch_of("aarch64"), TargetArch::One(Arch::Aarch64));
        assert!(matches!(arch_of("s390x"), TargetArch::Foreign(_)));
    }

    #[test]
    fn zstd_databases_and_broken_ones() {
        // A zstd-compressed database, as some repositories publish.
        let tar = tarball(&[("thing", "1-1", "A thing", "x86_64")]);
        let zst = ruzstd::encoding::compress_to_vec(tar.as_slice(), ruzstd::encoding::CompressionLevel::Fastest);
        let repos = arch_system(
            "zstd",
            "[good]\n[broken]\n[xz]\n",
            &[
                ("good", zst),
                ("broken", b"this is not an archive at all".to_vec()),
                ("xz", vec![0xfd, b'7', b'z', b'X', b'Z', 0, 0]),
            ],
        );
        // The readable repository is listed; the others are skipped rather than fatal.
        let names: Vec<String> = repos.packages().iter().map(|p| p.name.clone()).collect();
        assert_eq!(names, ["thing"]);
        assert_eq!(repos.repos(), ["good"]);
    }

    #[test]
    fn the_cache_notices_a_refreshed_database() {
        let repos = arch_system("refresh", "[core]\n", &[("core", tarball(&[("a", "1-1", "A", "any")]))]);
        assert_eq!(repos.packages().len(), 1);
        let Backend::Pacman { sync_dir, .. } = &repos.backend else { unreachable!() };
        // "pacman -Sy" replaces the file.
        std::fs::write(
            sync_dir.join("core.db"),
            tarball(&[("a", "1-1", "A", "any"), ("b-longer-name", "2-1", "B", "any")]),
        )
        .unwrap();
        assert_eq!(repos.packages().len(), 2);
    }

    const APT_MAIN: &str = "Package: ripgrep\nArchitecture: amd64\nVersion: 14.1.0-1\nPriority: optional\nSection: universe/utils\nInstalled-Size: 5000\nDepends: libc6 (>= 2.34)\nFilename: pool/universe/r/rust-ripgrep/ripgrep_14.1.0-1_amd64.deb\nSize: 1300000\nSHA256: abc\nHomepage: https://github.com/BurntSushi/ripgrep\nDescription: Recursively searches directories for a regex pattern\n ripgrep is a line-oriented search tool.\n .\n Second paragraph.\nDescription-md5: 0123\n\nPackage: fonts-thing\nArchitecture: all\nVersion: 1.0-2\nDescription: Some fonts\n\nPackage: only-i386\nArchitecture: i386\nVersion: 1.0\nDescription: Foreign architecture\n\nPackage: broken-no-version\nDescription: skipped\n";
    const APT_UPDATES: &str = "Package: ripgrep\nArchitecture: amd64\nVersion: 14.1.1-1ubuntu0.1\nDescription: Recursively searches directories for a regex pattern\n";

    /// apt installs its candidate, not simply the newest: backports is asked for by name
    /// only, unless the person pins it up.
    #[test]
    fn apt_shows_the_version_apt_would_install() {
        let d = dir("apt-pin");
        let list = |suite: &str| format!("deb.debian.org_debian_dists_{suite}_main_binary-amd64_Packages");
        std::fs::write(
            d.join(list("bookworm")),
            "Package: ripgrep\nArchitecture: amd64\nVersion: 13.0.0-4\nDescription: x\n",
        )
        .unwrap();
        std::fs::write(
            d.join(list("bookworm-backports")),
            "Package: ripgrep\nArchitecture: amd64\nVersion: 14.1.1-1~bpo12+1\nDescription: x\n",
        )
        .unwrap();
        std::fs::write(
            d.join("deb.debian.org_debian_dists_bookworm-backports_InRelease"),
            "Suite: bookworm-backports\nNotAutomatic: yes\nButAutomaticUpgrades: yes\n",
        )
        .unwrap();
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let repos = |etc: std::path::PathBuf| {
            SystemRepos::new(Backend::Apt { lists_dir: d.clone(), status: d.join("status"), etc }, platform.clone())
        };
        let version =
            |repos: &SystemRepos| repos.packages().iter().find(|p| p.name == "ripgrep").unwrap().version.clone();
        assert_eq!(version(&repos(d.join("no-etc"))), "13.0.0-4", "not backports' newer one");
        let etc = d.join("etc");
        std::fs::create_dir_all(&etc).unwrap();
        std::fs::write(etc.join("preferences"), "Package: *\nPin: release a=bookworm-backports\nPin-Priority: 500\n")
            .unwrap();
        assert_eq!(version(&repos(etc)), "14.1.1-1~bpo12+1", "pinned up, it is what apt installs");
    }

    #[test]
    fn apt_lists_plain_and_compressed() {
        let d = dir("apt");
        std::fs::write(d.join("archive.ubuntu.com_ubuntu_dists_noble_universe_binary-amd64_Packages"), APT_MAIN)
            .unwrap();
        // The updates pocket is lz4-compressed, as on systems that keep lists compressed.
        let mut lz4 = lz4_flex::frame::FrameEncoder::new(Vec::new());
        lz4.write_all(APT_UPDATES.as_bytes()).unwrap();
        std::fs::write(
            d.join("archive.ubuntu.com_ubuntu_dists_noble-updates_universe_binary-amd64_Packages.lz4"),
            lz4.finish().unwrap(),
        )
        .unwrap();
        std::fs::write(d.join("archive.ubuntu.com_ubuntu_dists_noble_InRelease"), "not a package list").unwrap();
        std::fs::write(d.join("lock"), "").unwrap();

        // dpkg's record: ripgrep is installed (an older version), fonts-thing was removed.
        std::fs::write(
            d.join("status"),
            "Package: ripgrep\nStatus: install ok installed\nVersion: 14.1.0-1\n\nPackage: fonts-thing\nStatus: deinstall ok config-files\nVersion: 1.0-1\n",
        )
        .unwrap();
        let repos = SystemRepos::new(
            Backend::Apt { lists_dir: d.clone(), status: d.join("status"), etc: d.join("etc") },
            Platform::preset("linux-x64-debian").unwrap(),
        );
        assert!(repos.available_on(&Platform::preset("linux-x64-debian").unwrap()));
        assert!(!repos.available_on(&Platform::preset("linux-x64-arch").unwrap()));

        let names: Vec<String> = repos.packages().iter().map(|p| p.name.clone()).collect();
        assert_eq!(names, ["fonts-thing", "ripgrep"], "foreign-architecture and incomplete entries are left out");

        // The newer version from noble-updates wins, as it would with apt.
        let rg = repos.summary("ripgrep").unwrap();
        assert_eq!(rg.version.as_deref(), Some("14.1.1-1ubuntu0.1"));
        assert_eq!(rg.origin.as_deref(), Some("noble-updates/universe"));
        assert_eq!(rg.id.to_string(), "apt:ripgrep");
        assert_eq!(rg.installed_version.as_deref(), Some("14.1.0-1"), "what dpkg has, not what the archive offers");
        assert_eq!(repos.summary("fonts-thing").unwrap().installed_version, None, "removed packages are not installed");
        assert_eq!(repos.search("ripgrep", 5).unwrap()[0].installed_version.as_deref(), Some("14.1.0-1"));
        assert_eq!(repos.search("regex", 5).unwrap()[0].name, "ripgrep");
        assert_eq!(repos.releases("fonts-thing").unwrap()[0].assets[0].name, "fonts-thing (noble/universe)");
    }

    #[test]
    fn apt_repository_labels() {
        assert_eq!(
            apt_repo_label("archive.ubuntu.com_ubuntu_dists_noble-updates_main_binary-amd64_Packages.lz4"),
            "noble-updates/main"
        );
        assert_eq!(apt_repo_label("deb.debian.org_debian_dists_trixie_main_binary-arm64_Packages"), "trixie/main");
        assert_eq!(
            apt_repo_label("download.docker.com_linux_ubuntu_dists_noble_stable_binary-amd64_Packages"),
            "noble/stable"
        );
        assert_eq!(
            apt_repo_label("ppa.launchpadcontent.net_someone_ppa_ubuntu_dists_noble_main_binary-amd64_Packages"),
            "noble/main"
        );
        assert_eq!(apt_repo_label("example.org_flat_._Packages"), "example.org");
    }

    #[test]
    fn a_machine_without_the_package_manager_has_no_such_source() {
        let empty = dir("empty");
        let repos = SystemRepos::new(
            Backend::Pacman {
                sync_dir: empty.clone(),
                conf: empty.join("none"),
                local_dir: empty.join("none"),
                off_dir: None,
            },
            Platform::preset("linux-x64-arch").unwrap(),
        );
        assert!(!repos.available_on(&Platform::preset("linux-x64-arch").unwrap()), "pacman but no databases yet");
        assert!(repos.packages().is_empty());
        let missing = SystemRepos::new(
            Backend::Apt {
                lists_dir: "/definitely/not/here".into(),
                status: "/definitely/not/here".into(),
                etc: "/definitely/not/here".into(),
            },
            Platform::preset("linux-x64-debian").unwrap(),
        );
        assert!(!missing.available_on(&Platform::preset("linux-x64-debian").unwrap()));
    }

    #[test]
    fn a_menu_entry_says_how_its_app_is_started() {
        let entry =
            |exec: &str| format!("[Desktop Entry]\nName=Paint\nExec={exec}\n\n[Desktop Action new]\nExec=other\n");
        let started = |exec: &str| menu_entry_command(&entry(exec));
        assert_eq!(
            started("/usr/bin/vlc --started-from-file %U"),
            Some(("/usr/bin/vlc".into(), vec!["--started-from-file".into()]))
        );
        assert_eq!(
            started(r#"env GDK=x11 "/opt/My App/run" --title "100%%" %f"#),
            Some(("env".into(), vec!["GDK=x11".into(), "/opt/My App/run".into(), "--title".into(), "100%".into()]))
        );
        assert_eq!(started(r#"sh -c "echo \"hi\"""#), Some(("sh".into(), vec!["-c".into(), "echo \"hi\"".into()])));
        assert_eq!(started(""), None);
        assert_eq!(menu_entry_command("[Desktop Entry]\nName=Paint\n"), None, "nothing to start");
    }

    // dpkg's file names have a colon in them, which Windows does not allow in one.
    #[test]
    #[cfg(unix)]
    fn installed_packages_with_an_app_menu_entry_are_the_installed_apps() {
        let dir = std::env::temp_dir().join(format!("bilby-installed-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (local, menu) = (dir.join("local"), dir.join("applications"));
        std::fs::create_dir_all(&menu).unwrap();
        let package = |name: &str, files: &str| {
            let at = local.join(name);
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("files"), format!("%FILES%\n{files}")).unwrap();
        };
        package("vlc-3.0.21-4", "usr/\nusr/bin/vlc\nusr/share/applications/\nusr/share/applications/vlc.desktop\n");
        package("gtk-update-icon-cache-4.0-1", "usr/bin/gtk-update-icon-cache\n");
        package("htop-3.3.0-1", "usr/share/applications/htop.desktop\n");
        package(
            "octopi-0.17-1",
            "usr/share/applications/octopi-cachecleaner.desktop\nusr/share/applications/octopi.desktop\n",
        );
        std::fs::write(
            menu.join("octopi-cachecleaner.desktop"),
            "[Desktop Entry]\nName=Cache Cleaner - Octopi\nType=Application\n",
        )
        .unwrap();
        std::fs::write(menu.join("octopi.desktop"), "[Desktop Entry]\nName=Octopi\nType=Application\n").unwrap();
        package(
            "qt6-tools-6.8-1",
            "usr/share/applications/assistant.desktop\nusr/share/applications/designer.desktop\n",
        );
        std::fs::write(menu.join("vlc.desktop"), "[Desktop Entry]\nName=VLC media player\nName[de]=VLC\nType=Application\n\n[Desktop Action x]\nName=Other\n").unwrap();
        std::fs::write(menu.join("htop.desktop"), "[Desktop Entry]\nName=Htop\nType=Application\nTerminal=true\n")
            .unwrap();
        std::fs::write(
            menu.join("assistant.desktop"),
            "[Desktop Entry]\nName=Qt Assistant\nType=Application\nNoDisplay=true\n",
        )
        .unwrap();
        std::fs::write(menu.join("designer.desktop"), "[Desktop Entry]\nName=Qt Designer\nType=Application\n").unwrap();

        let pacman = Backend::Pacman {
            sync_dir: dir.join("sync"),
            conf: dir.join("pacman.conf"),
            local_dir: local,
            off_dir: None,
        };
        let apps = |backend: &Backend| -> Vec<(String, String)> {
            backend.installed_entries(&menu).into_iter().map(|(package, name, _)| (package, name)).collect()
        };
        assert_eq!(
            apps(&pacman),
            [
                ("octopi".to_string(), "Octopi".to_string()),
                ("qt6-tools".to_string(), "Qt Designer".to_string()),
                ("vlc".to_string(), "VLC media player".to_string())
            ],
            "what the menu shows, one line a package, its own entry first; nothing hidden or for a terminal"
        );

        // dpkg: a list of files for each package, beside its record of what is installed.
        let info = dir.join("dpkg").join("info");
        std::fs::create_dir_all(&info).unwrap();
        std::fs::write(info.join("vlc:amd64.list"), "/usr/bin/vlc\n/usr/share/applications/vlc.desktop\n").unwrap();
        std::fs::write(info.join("libc6:amd64.list"), "/usr/lib/libc.so.6\n").unwrap();
        let apt = Backend::Apt {
            lists_dir: dir.join("lists"),
            status: dir.join("dpkg").join("status"),
            etc: dir.join("etc"),
        };
        assert_eq!(apps(&apt), [("vlc".to_string(), "VLC media player".to_string())]);
        // Each comes with the entry that says how it is started.
        assert_eq!(apt.installed_entries(&menu)[0].2, Some(menu.join("vlc.desktop")));
        // One package by its name, as a package file the store installed is found
        // again: installed, with its version and entry; taken off with its settings
        // kept is not installed.
        std::fs::write(
            dir.join("dpkg").join("status"),
            "Package: vlc\nStatus: install ok installed\nVersion: 3.0.21-10\n\n\
             Package: google-chrome-stable\nStatus: deinstall ok config-files\nVersion: 159.0-1\n",
        )
        .unwrap();
        let apt = SystemRepos::new(apt, Platform::preset("linux-x64-debian").unwrap()).with_menu(menu.clone());
        assert_eq!(apt.on_device("vlc"), Some(("3.0.21-10".to_string(), Some(menu.join("vlc.desktop")))));
        assert_eq!(apt.on_device("google-chrome-stable"), None);
        assert_eq!(apt.on_device("libc6"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder of its own for a test, and a file in it with an old date, as one has that
    /// nothing has touched for a while.
    fn a_folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("crumpet-system-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn aged(file: &Path, text: &str) {
        std::fs::write(file, text).unwrap();
        let old = SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::OpenOptions::new().write(true).open(file).unwrap().set_modified(old).unwrap();
    }

    #[test]
    fn what_is_installed_is_read_once_and_again_when_the_record_changes() {
        let root = a_folder("installed-once");
        let record = root.join("installed");
        aged(&record, "P:mines\nV:1.0-r0\n\n");
        let repos = SystemRepos::new(
            Backend::Apk { cache_dir: root.clone(), installed: record.clone() },
            Platform::preset("linux-x64-alpine").unwrap(),
        )
        .with_menu(root.join("no-menu"));
        let first = repos.installed();
        assert!(Arc::ptr_eq(&first, &repos.installed()), "the same record is not read twice");
        assert_eq!(repos.on_device("mines"), Some(("1.0-r0".to_string(), None)));
        // An update.
        aged(&record, "P:mines\nV:1.10-r0\n\n");
        assert_eq!(repos.on_device("mines").unwrap().0, "1.10-r0");
        // And one that leaves the size and the date as they were.
        #[cfg(unix)]
        {
            let was = std::fs::metadata(&record).unwrap();
            // (The clock files are dated by moves on every few milliseconds.)
            std::thread::sleep(std::time::Duration::from_millis(50));
            std::fs::write(&record, "P:mines\nV:1.20-r0\n\n").unwrap();
            std::fs::File::open(&record).unwrap().set_modified(was.modified().unwrap()).unwrap();
            let now = std::fs::metadata(&record).unwrap();
            assert_eq!((now.len(), now.modified().unwrap()), (was.len(), was.modified().unwrap()));
            assert_eq!(repos.on_device("mines").unwrap().0, "1.20-r0");
        }
        // Taken off.
        aged(&record, "P:other\nV:1.0-r0\n\n");
        assert_eq!(repos.on_device("mines"), None);
        assert_eq!(repos.installed_names(), ["other"]);
        // Written to just now, more may come under the same date: read each time.
        std::fs::write(&record, "P:mines\nV:2.0-r0\n\n").unwrap();
        assert!(!Arc::ptr_eq(&repos.installed(), &repos.installed()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// pacman's record is a folder for each package: an update, a new one and one taken
    /// off each change the date of the folder they are in.
    #[cfg(unix)]
    #[test]
    fn a_package_that_comes_or_goes_changes_pacmans_folder() {
        let root = a_folder("pacman-local");
        let local = root.join("local");
        let settle = || {
            let old = SystemTime::now() - std::time::Duration::from_secs(3600);
            std::fs::File::open(&local).unwrap().set_modified(old).unwrap();
        };
        std::fs::create_dir_all(local.join("vlc-3.0.20-1")).unwrap();
        settle();
        let repos = SystemRepos::new(
            Backend::Pacman {
                sync_dir: root.join("sync"),
                conf: root.join("pacman.conf"),
                local_dir: local.clone(),
                off_dir: None,
            },
            Platform::preset("linux-x64-arch").unwrap(),
        );
        let first = repos.installed();
        assert!(Arc::ptr_eq(&first, &repos.installed()));
        std::fs::rename(local.join("vlc-3.0.20-1"), local.join("vlc-3.0.21-1")).unwrap();
        assert_eq!(repos.installed()["vlc"], "3.0.21-1");
        settle();
        assert_eq!(repos.installed().len(), 1);
        std::fs::create_dir(local.join("htop-3.4.1-1")).unwrap();
        assert_eq!(repos.installed().len(), 2);
        settle();
        std::fs::remove_dir(local.join("vlc-3.0.21-1")).unwrap();
        assert_eq!(repos.installed().keys().collect::<Vec<_>>(), ["htop"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// rpm is asked where its database is and what is installed; asked again only once
    /// the database, or the `-wal` beside it that SQLite writes to first, has changed.
    #[cfg(unix)]
    #[test]
    fn rpm_is_asked_again_only_once_its_database_changed() {
        let root = a_folder("rpm-kept");
        let (rpm, db) = (root.join("rpm"), root.join("db"));
        std::fs::create_dir_all(&db).unwrap();
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in --eval) echo '{db}' ;; -qa) echo x >> '{root}/asked'; cat '{root}/list' ;; esac\n",
            db = db.display(),
            root = root.display()
        );
        a_program(&rpm, &script);
        let asked = || std::fs::read_to_string(root.join("asked")).unwrap_or_default().lines().count();
        let list = |text: &str| std::fs::write(root.join("list"), text).unwrap();
        let repos = SystemRepos::new(
            Backend::Dnf { dnf: root.join("no-dnf"), rpm, cache_dirs: Vec::new() },
            Platform::preset("linux-x64-fedora").unwrap(),
        )
        .with_menu(root.join("no-menu"));
        // With no database to be seen, nothing would tell of a change: asked each time.
        list("vlc\t0:3.0.21-1\n");
        repos.installed();
        repos.installed();
        assert_eq!(asked(), 2);
        assert!(!repos.installed_ready());

        aged(&db.join("rpmdb.sqlite"), "one");
        assert_eq!(repos.installed()["vlc"], "3.0.21-1");
        assert!(repos.installed_ready());
        repos.installed_names();
        assert_eq!(repos.on_device("vlc").unwrap().0, "3.0.21-1");
        assert_eq!(asked(), 3, "once for all of them");

        // A change that is still only in the -wal, then one more there, then moved over.
        list("vlc\t0:3.0.22-1\n");
        aged(&db.join("rpmdb.sqlite-wal"), "change");
        assert!(!repos.installed_ready());
        assert_eq!(repos.installed()["vlc"], "3.0.22-1");
        list("vlc\t0:3.0.23-1\n");
        aged(&db.join("rpmdb.sqlite-wal"), "change and another");
        assert_eq!(repos.installed()["vlc"], "3.0.23-1");
        list("bash\t0:5.2-1\n");
        std::fs::remove_file(db.join("rpmdb.sqlite-wal")).unwrap();
        assert_eq!(repos.on_device("vlc"), None);

        // An rpm that could not answer has not said that nothing is installed.
        list("");
        aged(&db.join("rpmdb.sqlite"), "two!");
        assert!(repos.installed().is_empty());
        list("bash\t0:5.2-1\n");
        assert_eq!(repos.installed().len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A made-up dnf that notes each time it is asked, with one list on disk.
    #[cfg(unix)]
    struct MadeUpDnf {
        root: PathBuf,
        dnf: PathBuf,
    }

    #[cfg(unix)]
    impl MadeUpDnf {
        const LINE: &str = "vlc\t1:3.0.24-3.fc45\tx86_64\tfedora\t1000\tGPLv2\thttps://www.videolan.org\tA player";

        fn new(name: &str) -> MadeUpDnf {
            let root = a_folder(name);
            std::fs::create_dir_all(root.join("lists/fedora-1/repodata")).unwrap();
            std::fs::create_dir_all(root.join("settings")).unwrap();
            aged(&root.join("lists/fedora-1/repodata/aa-primary.xml.zst"), "a list");
            aged(&root.join("settings/fedora.repo"), "enabled=1");
            let it = MadeUpDnf { dnf: root.join("dnf"), root };
            it.answers(&format!("printf '{}\\n'", Self::LINE));
            it
        }

        fn answers(&self, script: &str) {
            a_program(&self.dnf, &format!("#!/bin/sh\necho x >> '{}/asked'\n{script}\n", self.root.display()));
        }

        /// The names dnf lists, asked of a client just started.
        fn at_a_start(&self, platform: &str) -> Vec<String> {
            let backend = Backend::Dnf {
                dnf: self.dnf.clone(),
                rpm: self.root.join("no-rpm"),
                cache_dirs: vec![self.root.join("lists")],
            };
            let repos = SystemRepos::new(backend, Platform::preset(platform).unwrap())
                .with_settings(vec![self.root.join("settings")])
                .kept_in(&self.root.join("cache"));
            repos.packages().iter().map(|package| package.name.clone()).collect()
        }

        fn asked(&self) -> usize {
            std::fs::read_to_string(self.root.join("asked")).unwrap_or_default().lines().count()
        }

        fn kept(&self) -> PathBuf {
            self.root.join("cache/dnf-list.txt")
        }
    }

    #[cfg(unix)]
    #[test]
    fn dnfs_list_is_kept_from_one_start_to_the_next_until_its_lists_change() {
        let made_up = MadeUpDnf::new("dnf-kept");
        let start = || made_up.at_a_start("linux-x64-fedora");
        assert_eq!(start(), ["vlc"]);
        assert_eq!(start(), ["vlc"]);
        assert_eq!(made_up.asked(), 1, "the second start reads what the first kept");

        // A list refreshed (it comes under a new name, or as the same with other contents).
        let lists = made_up.root.join("lists/fedora-1/repodata");
        std::fs::rename(lists.join("aa-primary.xml.zst"), lists.join("bb-primary.xml.zst")).unwrap();
        start();
        assert_eq!(made_up.asked(), 2);
        std::fs::write(lists.join("bb-primary.xml.zst"), "a list").unwrap();
        start();
        assert_eq!(made_up.asked(), 3, "the same size, another date");
        // A repository switched off, with the file's size and date as they were.
        aged(&made_up.root.join("settings/fedora.repo"), "enabled=0");
        start();
        assert_eq!(made_up.asked(), 4);
        // Another processor's list is another list. (An aarch64 dnf is asked for it.)
        let kept = std::fs::read(made_up.kept()).unwrap();
        let mut arm = Platform::preset("linux-x64-fedora").unwrap();
        arm.arch = Arch::Aarch64;
        let repos = |platform: Platform| {
            let backend = Backend::Dnf {
                dnf: made_up.dnf.clone(),
                rpm: "rpm".into(),
                cache_dirs: vec![made_up.root.join("lists")],
            };
            SystemRepos::new(backend, platform)
        };
        let mark = repos(arm.clone()).backend.files();
        assert_ne!(repos(arm).kept_as(&mark), repos(Platform::preset("linux-x64-fedora").unwrap()).kept_as(&mark));
        assert_eq!(std::fs::read(made_up.kept()).unwrap(), kept);
        assert_eq!(start(), ["vlc"]);
        assert_eq!(made_up.asked(), 4);
        let beside: Vec<_> =
            std::fs::read_dir(made_up.root.join("cache")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(beside, ["dnf-list.txt"], "nothing half-written is left");
        let _ = std::fs::remove_dir_all(&made_up.root);
    }

    #[cfg(unix)]
    #[test]
    fn a_kept_dnf_list_that_is_not_whole_is_not_read_and_an_answer_cut_short_is_not_kept() {
        let made_up = MadeUpDnf::new("dnf-not-whole");
        let start = || made_up.at_a_start("linux-x64-fedora");
        start();
        let whole = std::fs::read(made_up.kept()).unwrap();
        // Cut short anywhere (in its first line, after it, in the list), empty, or not text.
        for spoilt in [&whole[..10], &whole[..70], &whole[..whole.len() - 5], b"", b"\xff\xfe\n\xff"] {
            std::fs::write(made_up.kept(), spoilt).unwrap();
            let before = made_up.asked();
            assert_eq!(start(), ["vlc"]);
            assert_eq!(made_up.asked(), before + 1);
            assert_eq!(std::fs::read(made_up.kept()).unwrap(), whole, "kept whole again");
        }
        // A dnf that stopped half way: what it said is shown, and asked for again next time.
        std::fs::remove_file(made_up.kept()).unwrap();
        made_up.answers(&format!("printf '{}\\n'; exit 1", MadeUpDnf::LINE));
        assert_eq!(start(), ["vlc"]);
        assert!(!made_up.kept().exists());
        // The lists changed while it answered, as at the very first asking, when it
        // fetches them: which of them it answered from is not known.
        let new = made_up.root.join("lists/fedora-1/repodata/cc-primary.xml.zst");
        made_up.answers(&format!("echo more > '{}'; printf '{}\\n'", new.display(), MadeUpDnf::LINE));
        assert_eq!(start(), ["vlc"]);
        assert!(!made_up.kept().exists());
        // No list to be seen at all: nothing would say that it had changed.
        std::fs::remove_dir_all(made_up.root.join("lists")).unwrap();
        made_up.answers(&format!("printf '{}\\n'", MadeUpDnf::LINE));
        assert_eq!(start(), ["vlc"]);
        assert!(!made_up.kept().exists());
        let _ = std::fs::remove_dir_all(&made_up.root);
    }

    #[test]
    fn a_source_is_ready_only_while_all_that_a_summary_reads_is_read_and_current() {
        let root = a_folder("ready");
        let (lists, catalog) = (root.join("lists"), root.join("catalog"));
        std::fs::create_dir_all(&lists).unwrap();
        std::fs::create_dir_all(&catalog).unwrap();
        let list = lists.join("deb.example_dists_stable_main_binary-amd64_Packages");
        aged(&list, "Package: vlc\nVersion: 3.0.21\nArchitecture: amd64\n\n");
        let new = |platform: &Platform| {
            let backend = Backend::Apt { lists_dir: lists.clone(), status: root.join("status"), etc: root.join("etc") };
            SystemRepos::new(backend, platform.clone())
                .with_appstream(vec![catalog.clone()])
                .with_metainfo(root.join("metainfo"))
                .with_menu(root.join("menu"))
        };
        let mut desk = Platform::preset("linux-x64-debian").unwrap();
        let repos = new(&desk);
        assert!(!repos.ready(), "nothing is read yet");
        repos.packages();
        assert!(!repos.ready(), "the catalog of apps is not");
        repos.kinds();
        assert!(repos.ready());
        {
            let _reading = repos.cache.lock().unwrap();
            assert!(!repos.ready(), "being read just now, on another thread");
        }
        // Refreshed: whoever asks next would read it all again.
        aged(&list, "Package: vlc\nVersion: 3.0.22-1\nArchitecture: amd64\n\n");
        assert!(!repos.ready());
        repos.warm_up();
        assert!(repos.ready());
        // A phone's summary says what the app's own files declare, too.
        desk.handheld = true;
        let phone = new(&desk);
        phone.packages();
        phone.kinds();
        assert!(!phone.ready());
        phone.warm_up();
        assert!(phone.ready());
        // A made-up list is there from the start.
        let fixed = Backend::Fixed { kind: SourceKind::Apt, packages: Vec::new(), installed: Vec::new() };
        let made_up = SystemRepos::new(fixed, Platform::preset("linux-x64-debian").unwrap());
        assert!(made_up.with_appstream(Vec::new()).ready());
        let _ = std::fs::remove_dir_all(&root);
    }
}
