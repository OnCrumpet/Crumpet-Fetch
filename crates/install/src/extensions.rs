//! Putting add-ons into apps, and taking them out again: extensions for VSCodium and
//! Code - OSS, Blender, Kodi and GNOME. (Add-ons for games are in [`crate::addons`].)
//!
//! Finding hands over an [`Extension`]. The app installs it, never this module: it alone
//! knows where its add-ons go and which of them it can use. Here it is told to, by the way
//! it has for that, and asked afterwards whether the add-on is there.
//!
//! - **VSCodium, Code - OSS:** the file is fetched, checked, and handed to the editor's own
//!   command (`codium --install-extension <file>`).
//! - **Blender**, from 4.2 on: the same, with `blender --command extension install-file`.
//!   It goes into Blender's own list for its site where there is one, so that Blender tells
//!   of newer versions as it does for those that were installed in it.
//! - **Kodi** and **GNOME** fetch their add-ons themselves, and ask the person themselves
//!   (see `kodi` and `gnome`). Both have to be running.
//!
//! An add-on runs with all that its app may do. Nothing here can tell a good one from a bad
//! one. What is made sure of is that a file comes from the site's own host over `https` and
//! has the checksum that the site says. Programs are started with their arguments as a list,
//! never through a shell, and nothing here needs an administrator.
//!
//! `<settings>/extensions.json` says what was installed from here, so that it can be listed
//! and taken away. Whether it is still there, the app is asked.
//!
//! \[Tried on Linux on 2026-12-29: VSCodium 1.143's own command, the command line of
//! Blender 5.3.1 (from its Python module), Kodi 20.5, and GNOME Shell 46 without its site.
//! Not tried: Flatpaks, Snaps and Steam's copy of these apps, Windows, and Macs.\]

#[cfg(target_os = "linux")]
mod gnome;
mod kodi;

use crate::install::APPIMAGE_SAYS;
use crate::install::{journal, Dirs};
use crate::side_program;
use crumpet_fetch::addons::apps::{self, App, Extension, File, Here, Key, Site};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::library::{now_unix, write_private};
use crumpet_fetch::model::AppId;
use crumpet_fetch::platform::Os;
use crumpet_fetch::told::{Action, Told};
use crumpet_fetch::turn::Turn;
use crumpet_fetch::version::is_newer;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// A copy of an app on this device that add-ons can go into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppCopy {
    pub app: &'static App,
    pub here: Here,
}

/// An add-on that an app was given from here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Installed {
    /// The add-on's id, as `AppId` writes it.
    pub id: String,
    pub name: String,
    /// What the app calls it.
    pub word: String,
    /// As the app said it once it was there.
    pub version: String,
    /// The copy of the app it is in: see [`AppCopy`].
    pub program: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flatpak: Option<String>,
    pub installed_at: u64,
}

impl Installed {
    /// What the person does to use it, where there is something to do.
    pub fn next_step(&self) -> Option<&'static str> {
        let id = AppId::parse(&self.id)?;
        let key = Key::read(&id.key)?;
        match key.site {
            Site::OpenVsx => Some("If the editor is open, close it and start it again."),
            Site::Blender if key.whose == THEMES => Some("Choose it in Blender's preferences, under Themes."),
            Site::Blender => Some("If Blender is open, close it and start it again."),
            Site::Kodi | Site::Gnome => None,
        }
    }

    pub(crate) fn is_in(&self, copy: &AppCopy) -> bool {
        self.program == copy.here.program && self.flatpak.as_deref() == copy.here.flatpak
    }
}

const THEMES: &str = "themes"; // (not shown)

/// Does the app of this site ask the person itself, in a window of its own, before it
/// installs? The client then says to look there while it waits.
pub fn asks_itself(site: Site) -> bool {
    matches!(site, Site::Kodi | Site::Gnome)
}

/// The copies of its app on this device that this add-on can go into, the likeliest first.
/// Empty where the app is not here. (Of Kodi and GNOME it is the one that is running that
/// is asked, whichever is given.)
pub fn copies(dirs: &Dirs, os: Os, id: &AppId) -> Vec<AppCopy> {
    let Some(key) = Key::read(&id.key) else { return Vec::new() };
    apps::of(key.site).flat_map(|app| app.here(dirs, os).into_iter().map(move |here| AppCopy { app, here })).collect()
}

/// Install the add-on into this copy of its app, or bring it up to date there. `progress`
/// is told what has come in, and asked at least every few seconds whether to go on.
pub fn install(
    http: &dyn Http,
    dirs: &Dirs,
    extension: &Extension,
    copy: &AppCopy,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Installed> {
    safe(&extension.word)?;
    let done = match &extension.file {
        Some(file) => from_file(http, dirs, extension, file, copy, progress),
        None => by_itself(extension, &mut || progress(0, None)),
    };
    let version = match done {
        Ok(version) => version,
        Err(e) => {
            journal::note(format!("Failed: {e}")); // (not shown)
            return Err(e);
        }
    };
    journal::note(format!("{} {version} is in {}", extension.name, copy.app.name)); // (not shown)
    let done = Installed {
        id: extension.id.to_string(),
        name: extension.name.clone(),
        word: extension.word.clone(),
        version,
        program: copy.here.program.clone(),
        flatpak: copy.here.flatpak.map(str::to_string),
        installed_at: now_unix(),
    };
    change(dirs, |all| {
        all.retain(|one| one.id != done.id || !one.is_in(copy));
        all.push(done.clone());
    })?;
    Ok(done)
}

/// What was installed from here and not taken away from here. The person may have removed one
/// in the app since: see [`version_there`].
pub fn installed(dirs: &Dirs) -> Result<Vec<Installed>> {
    let text = match std::fs::read(list(dirs)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    serde_json::from_slice(&text).map_err(|e| {
        Told::new("The list of your add-ons can't be read, so nothing was changed.")
            .detail(format!("The file {} is damaged ({e}).", list(dirs).display()))
            .into()
    })
}

/// Which version of an add-on is in this copy of its app, by what the app itself says. `None`
/// where it is not there. This starts the app's command line, which takes a second or more.
pub fn version_there(
    site: Site,
    word: &str,
    copy: &AppCopy,
    going: &mut dyn FnMut() -> bool,
) -> Result<Option<String>> {
    safe(word)?;
    match site {
        Site::OpenVsx => in_the_editor(copy, word, going),
        Site::Blender => Ok(in_blender(&repositories(copy, going)?, word).map(|(_, version)| version)),
        Site::Kodi => kodi::Running::usual().version(word),
        #[cfg(target_os = "linux")]
        Site::Gnome => gnome::version(word),
        #[cfg(not(target_os = "linux"))]
        Site::Gnome => Ok(None),
    }
}

/// Take an add-on out of the app it was put into. One that is gone already is only taken off
/// the list.
pub fn remove(dirs: &Dirs, os: Os, one: &Installed, going: &mut dyn FnMut() -> bool) -> Result<()> {
    // (What is run is the app as it is found now, never what the list says to run.)
    let id = AppId::parse(&one.id);
    let copy = id.as_ref().and_then(|id| copies(dirs, os, id).into_iter().find(|copy| one.is_in(copy)));
    let site = id.as_ref().and_then(|id| Key::read(&id.key)).map(|key| key.site);
    if let (Some(site), Some(copy)) = (site, copy) {
        safe(&one.word)?;
        match site {
            Site::OpenVsx => {
                let said = ask(&copy, &["--uninstall-extension", &one.word].map(OsStr::new), going)?; // (not shown)
                if !said.ended_well && in_the_editor(&copy, &one.word, going)?.is_some() {
                    return Err(not_removed(&copy, &said));
                }
            }
            Site::Blender => {
                if let Some((repository, _)) = in_blender(&repositories(&copy, going)?, &one.word) {
                    let word = format!("{repository}.{}", one.word);
                    let said = ask(&copy, &["--command", "extension", "remove", &word].map(OsStr::new), going)?; // (not shown)
                    if in_blender(&repositories(&copy, going)?, &one.word).is_some() {
                        return Err(not_removed(&copy, &said));
                    }
                }
            }
            Site::Kodi => {
                if !matches!(kodi::Running::usual().version(&one.word), Ok(None)) {
                    return Err(kodi::removes_its_own());
                }
            }
            #[cfg(target_os = "linux")]
            Site::Gnome => gnome::remove(&one.word)?,
            #[cfg(not(target_os = "linux"))]
            Site::Gnome => {}
        }
    }
    // (It may have been put in again since `one` was read, which is still that.)
    let is_it = |other: &Installed| other.id == one.id && other.program == one.program && other.flatpak == one.flatpak;
    change(dirs, |all| all.retain(|other| !is_it(other)))
}

fn list(dirs: &Dirs) -> PathBuf {
    dirs.config.join("extensions.json")
}

fn change(dirs: &Dirs, change: impl FnOnce(&mut Vec<Installed>)) -> Result<()> {
    std::fs::create_dir_all(&dirs.config)?;
    let _turn = Turn::wait(&list(dirs));
    let mut all = installed(dirs)?;
    change(&mut all);
    write_private(&list(dirs), &serde_json::to_vec(&all)?)
}

/// What an app calls an add-on ends up on command lines and in what Kodi is told to do: only
/// what cannot be taken for anything else there.
fn safe(word: &str) -> Result<()> {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@');
    if word.is_empty() || word.starts_with(['-', '.', '@']) || word.contains("..") || !word.chars().all(plain) {
        return Err(Error::Unsupported("This add-on has a name that can't be handed to its app.".to_string()));
    }
    Ok(())
}

/// Kodi and GNOME, which are told what to install and do all of it themselves.
fn by_itself(extension: &Extension, going: &mut dyn FnMut() -> bool) -> Result<String> {
    match extension.site {
        Site::Kodi => kodi::Running::usual().install(&extension.word, going),
        #[cfg(target_os = "linux")]
        Site::Gnome => gnome::install(&extension.word, going),
        _ => Err(Error::Unsupported("This add-on can't be installed on this device.".to_string())),
    }
}

/// Where a site's own files are. (Open VSX's lead on to where Eclipse keeps them.)
fn its_host(site: Site) -> Option<&'static str> {
    match site {
        Site::OpenVsx => Some("https://open-vsx.org/"),
        Site::Blender => Some("https://extensions.blender.org/"),
        Site::Kodi | Site::Gnome => None,
    }
}

fn from_file(
    http: &dyn Http,
    dirs: &Dirs,
    extension: &Extension,
    file: &File,
    copy: &AppCopy,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<String> {
    if !its_host(extension.site).is_some_and(|host| file.url.starts_with(host)) {
        return Err(Error::Unsupported(
            "This add-on's file isn't at the site it is from, so it was not fetched.".to_string(),
        ));
    }
    // Asked before anything is fetched.
    let place = match extension.site {
        Site::Blender => {
            right_blender(extension, copy, &mut || progress(0, file.size))?;
            Some(for_its_site(&repositories(copy, &mut || progress(0, file.size))?)?)
        }
        _ => None,
    };
    let mut random = [0u8; 8];
    let _ = getrandom::fill(&mut random);
    // (The editor tells a file from the name of an add-on by its ending.)
    let ending = if extension.site == Site::OpenVsx { "vsix" } else { "zip" }; // (not shown)
    let folder = dirs.cache.join("extensions").join(crumpet_fetch::http::hex(&random));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("add-on.{ending}")); // (not shown)
    let done = (|| {
        fetch(http, file, &path, progress)?;
        let mut going = || progress(file.size.unwrap_or(0), file.size);
        let said = match &place {
            Some(repository) => {
                let mut args = ["--command", "extension", "install-file", "-r", repository].map(OsStr::new).to_vec(); // (not shown)
                                                                                                                      // (A theme would be put on at once in place of the person's own.)
                if !extension.id.key.contains(&format!("/{THEMES}/")) {
                    args.push(OsStr::new("--enable")); // (not shown)
                }
                args.push(path.as_os_str());
                ask_with(copy, Some(&folder), &args, &mut going)?
            }
            None => ask_with(copy, Some(&folder), &[OsStr::new("--install-extension"), path.as_os_str()], &mut going)?, // (not shown)
        };
        // Blender ends well also when it installed nothing, so what counts for both is
        // whether the add-on is there.
        match version_there(extension.site, &extension.word, copy, &mut going)? {
            Some(version) if !is_newer(&extension.version, &version) => Ok(version),
            _ => Err(Told::new(format!("{} did not install the add-on.", copy.app.name))
                .that_names_others()
                .detail(format!("{} said: {}", copy.app.name, said.why()))
                .action(Action::TryAgain)
                .into()),
        }
    })();
    let _ = std::fs::remove_dir_all(&folder);
    done
}

/// An add-on larger than this is not fetched where its site doesn't say how large it is.
const MOST: u64 = 2 * 1024 * 1024 * 1024;

fn fetch(http: &dyn Http, file: &File, path: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<()> {
    journal::note(format!("Fetching {}", file.url)); // (not shown)
    let most = file.size.unwrap_or(MOST);
    let mut over = false;
    let sum = http.download(&file.url, path, &mut |done, total| {
        over |= done > most;
        !over && progress(done, total.or(file.size))
    });
    match sum {
        Err(Error::Cancelled) if over => {
            Err(Told::new("The download is larger than its site says, so nothing was installed.")
                .action(Action::TryAgain)
                .into())
        }
        Err(e) => Err(e),
        Ok(actual) if !actual.eq_ignore_ascii_case(&file.sha256) => {
            Err(Error::DigestMismatch { expected: file.sha256.clone(), actual })
        }
        Ok(_) => Ok(()),
    }
}

/// What an app's command line said.
struct Said {
    out: String,
    log: Vec<String>,
    ended_well: bool,
}

impl Said {
    /// The first thing it called an error, else the last thing it said.
    fn why(&self) -> String {
        let lines = || self.log.iter().map(String::as_str).chain(self.out.lines()).map(str::trim);
        let error = |line: &&str| line.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("error")); // (not shown)
        let found = lines().find(error).or_else(|| lines().rfind(|line| !line.is_empty()));
        found.unwrap_or("It stopped without saying why.").to_string()
    }
}

fn ask(copy: &AppCopy, args: &[&OsStr], going: &mut dyn FnMut() -> bool) -> Result<Said> {
    ask_with(copy, None, args, going)
}

/// Run the app's command line. A Flatpak is shown the one `folder` that the file is in, for
/// this one time, whatever it may read otherwise.
fn ask_with(copy: &AppCopy, folder: Option<&Path>, args: &[&OsStr], going: &mut dyn FnMut() -> bool) -> Result<Said> {
    let mut command = std::process::Command::new(&copy.here.program);
    if let Some(id) = copy.here.flatpak {
        command.arg("run");
        if let Some(folder) = folder {
            let mut shown = std::ffi::OsString::from("--filesystem="); // (not shown)
            shown.push(folder);
            shown.push(":ro"); // (not shown)
            command.arg(shown);
        }
        command.arg(id);
    }
    command.args(args);
    for name in APPIMAGE_SAYS {
        command.env_remove(name);
    }
    journal::note(format!("$ {command:?}")); // (not shown)
    let mut log = Vec::new();
    let mut keep = |line: &str| {
        journal::note(line);
        log.push(line.to_string());
        Ok(())
    };
    let answer = side_program::run(command, &|_| None, &mut keep, going)?;
    answer.out.lines().for_each(journal::note);
    Ok(Said { out: answer.out, log, ended_well: answer.ended_well })
}

fn not_removed(copy: &AppCopy, said: &Said) -> Error {
    Told::new(format!("{} did not remove the add-on.", copy.app.name))
        .that_names_others()
        .detail(format!("{} said: {}", copy.app.name, said.why()))
        .action(Action::TryAgain)
        .into()
}

/// `redhat.java@1.2.3`, one to a line. (The editor writes the names in small letters.)
fn in_the_editor(copy: &AppCopy, word: &str, going: &mut dyn FnMut() -> bool) -> Result<Option<String>> {
    let said = ask(copy, &["--list-extensions", "--show-versions"].map(OsStr::new), going)?; // (not shown)
    if !said.ended_well {
        return Err(Told::new(format!("{} did not say which add-ons it has.", copy.app.name))
            .that_names_others()
            .detail(format!("{} said: {}", copy.app.name, said.why()))
            .action(Action::TryAgain)
            .into());
    }
    let one = |line: &str| {
        let (name, version) = line.trim().rsplit_once('@')?;
        name.eq_ignore_ascii_case(word).then(|| version.to_string())
    };
    Ok(said.out.lines().find_map(one))
}

/// Is this copy of Blender one that the add-on works in? The site has them for 4.2 and later.
fn right_blender(extension: &Extension, copy: &AppCopy, going: &mut dyn FnMut() -> bool) -> Result<()> {
    let said = ask(copy, &[OsStr::new("--version")], going)?; // (not shown)
    let number = said.out.lines().find_map(|line| line.trim().strip_prefix("Blender ")).unwrap_or_default(); // (not shown)
    let number = number.split_whitespace().next().unwrap_or_default();
    if number.is_empty() {
        return Err(Told::new("Blender did not say which version it is, so nothing was installed.")
            .detail(format!("Blender said: {}", said.why()))
            .action(Action::TryAgain)
            .into());
    }
    let oldest = match extension.app_from.as_deref() {
        Some(from) if is_newer(from, "4.2") => from,
        _ => "4.2",
    };
    if is_newer(oldest, number) {
        return Err(Told::new("This add-on needs a newer version of Blender.")
            .detail(format!("It needs Blender {oldest} or later. This one is Blender {number}."))
            .into());
    }
    match extension.app_before.as_deref() {
        Some(before) if !is_newer(before, number) => {
            Err(Told::new("This add-on doesn't work in this version of Blender yet.")
                .detail(format!("It is for versions before Blender {before}. This one is Blender {number}."))
                .into())
        }
        _ => Ok(()),
    }
}

/// One of the folders that Blender keeps add-ons in, each for the site they come from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Repository {
    id: String,
    folder: PathBuf,
    url: String,
}

fn repositories(copy: &AppCopy, going: &mut dyn FnMut() -> bool) -> Result<Vec<Repository>> {
    Ok(read_repositories(&ask(copy, &["--command", "extension", "repo-list"].map(OsStr::new), going)?.out))
    // (not shown)
}

/// ```text
/// blender_org:
///     name: "extensions.blender.org"
///     directory: "/home/…/.config/blender/5.3/extensions/blender_org"
///     url: "https://extensions.blender.org/api/v1/extensions/"
/// ```
fn read_repositories(said: &str) -> Vec<Repository> {
    let mut found: Vec<Repository> = Vec::new();
    for line in said.lines() {
        match line.strip_suffix(':').filter(|id| !id.starts_with(char::is_whitespace) && safe(id).is_ok()) {
            Some(id) => found.push(Repository { id: id.to_string(), ..Repository::default() }),
            None => {
                let (Some(one), Some((name, value))) = (found.last_mut(), line.trim().split_once(": ")) else {
                    continue;
                };
                // (Written as Python writes a text, which for these is as JSON does.)
                let value = serde_json::from_str::<String>(value).unwrap_or_default();
                match name {
                    "directory" => one.folder = PathBuf::from(value), // (not shown)
                    "url" => one.url = value,                         // (not shown)
                    _ => {}
                }
            }
        }
    }
    found
}

/// Blender's own list for its site, else the one for what a person installs from a file.
fn for_its_site(all: &[Repository]) -> Result<String> {
    let site = all.iter().find(|one| its_host(Site::Blender).is_some_and(|host| one.url.starts_with(host)));
    let own = site.or_else(|| all.iter().find(|one| one.id == "user_default")); // (not shown)
    own.map(|one| one.id.clone()).ok_or_else(|| {
        Told::new("Blender has no place for add-ons, so nothing was installed.")
            .detail("Add a repository in Blender's preferences, under Get Extensions, then try again.")
            .action(Action::TryAgain)
            .into()
    })
}

/// The repository that the add-on is in, and its version there, from the add-on's own file.
fn in_blender(all: &[Repository], word: &str) -> Option<(String, String)> {
    all.iter().find_map(|one| {
        let about = std::fs::read_to_string(one.folder.join(word).join("blender_manifest.toml")).ok()?;
        // (Its own lines come before the first `[table]`.)
        let version = about.lines().take_while(|line| !line.starts_with('[')).find_map(|line| {
            let (name, value) = line.split_once('=')?;
            let value = value.split('#').next()?.trim().trim_matches(['"', '\'']);
            (name.trim() == "version").then(|| value.to_string()) // (not shown)
        })?;
        Some((one.id.clone(), version))
    })
}

// (With scripts in place of the apps.)
#[cfg(all(test, unix))]
mod tests;
