//! Installing with Scoop on Windows. Scoop is set up the first time by its own
//! installer, with what it needs, and from then on it is asked for one program at a
//! time: the person never sees a terminal. <https://github.com/ScoopInstaller/Scoop>
//!
//! Scoop is a set of PowerShell scripts, and how one ended says little: `scoop install`
//! ends well having refused, and `scoop uninstall` ends well for a program that is
//! running and stayed. So what counts is what is in Scoop's folder afterwards.

use super::{journal, run_program};
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::model::{valid_key, SourceKind};
use crumpet_fetch::source::scoop::{installed_at, root_here};
use crumpet_fetch::told::{Action, Told, NAME};
use std::path::{Path, PathBuf};

/// Scoop's own installer, where its website's instructions have it from.
const INSTALLER: &str = "https://raw.githubusercontent.com/ScoopInstaller/Install/master/install.ps1"; // (not shown)

type Progress<'a> = dyn FnMut(u64, Option<u64>) -> bool + 'a;
/// Runs one of PowerShell's scripts with these words after it.
type Run<'a> = dyn Fn(&Path, &[&str], &mut Progress) -> Result<()> + 'a;

/// Windows' own PowerShell, by its whole path. The rules of this Windows on running
/// scripts are set aside for this one run and not changed: a new Windows runs none.
fn powershell(script: &Path, words: &[&str], progress: &mut Progress) -> Result<()> {
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows")); // (not shown)
    let program = windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"); // (not shown)
    let script = script.display().to_string();
    let first = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", script.as_str()]; // (not shown)
    run_program(&program, &[&first[..], words].concat(), "Scoop", progress)
}

/// The list and the name in a key ("extras/harbor").
fn parts(key: &str) -> Result<(&str, &str)> {
    key.split_once('/')
        .filter(|_| valid_key(SourceKind::Scoop, key))
        .ok_or_else(|| Error::Unsupported(format!("\"{key}\" is not the name of a program in Scoop.")))
    // (not shown)
}

fn root() -> Result<PathBuf> {
    root_here().filter(|_| cfg!(windows)).ok_or_else(|| Error::Unsupported("Scoop is only for Windows.".to_string()))
}

/// Is Scoop here already, so that installing with it brings nothing else?
pub(super) fn is_set_up() -> bool {
    root().is_ok_and(|root| root.join("apps").join("scoop").join("current").is_dir())
    // (not shown)
}

/// Install the program `key`, or bring it up to date where Scoop has it already.
pub fn install(http: &dyn Http, dirs: &Dirs, key: &str, progress: &mut Progress) -> Result<()> {
    let git = dirs.programs.iter().any(|folder| folder.join("git.exe").is_file()); // (not shown)
    Scoop { root: root()?, run: &powershell, git }.install(http, &dirs.cache, key, progress)
}

/// Have Scoop take the program `name` off.
pub fn uninstall(name: &str) -> Result<()> {
    Scoop { root: root()?, run: &powershell, git: true }.uninstall(name, &mut |_, _| true)
}

struct Scoop<'a> {
    root: PathBuf,
    run: &'a Run<'a>,
    /// This computer has a git of its own.
    git: bool,
}

impl Scoop<'_> {
    fn program(&self) -> PathBuf {
        self.root.join("apps").join("scoop").join("current").join("bin").join("scoop.ps1")
        // (not shown)
    }

    fn scoop(&self, words: &[&str], progress: &mut Progress) -> Result<()> {
        (self.run)(&self.program(), words, progress)
    }

    fn set_up(&self, http: &dyn Http, cache: &Path, progress: &mut Progress) -> Result<()> {
        if self.program().is_file() {
            return Ok(());
        }
        journal::note("Setting up Scoop"); // (not shown)
        std::fs::create_dir_all(cache)?;
        let script = cache.join(format!("scoop-install-{}.ps1", std::process::id())); // (not shown)
        let done = http.download(INSTALLER, &script, &mut |_, _| true).and_then(|_| {
            // (Its installer will not run as an administrator unless told that it is
            // meant. Crumpet Market is one only where every program of the person's is.)
            (self.run)(&script, &["-RunAsAdmin"], progress) // (not shown)
        });
        let _ = std::fs::remove_file(&script);
        done?;
        if !self.program().is_file() {
            return Err(Told::new("Scoop could not be set up, so nothing was installed.")
                .detail(
                    "Scoop is the tool that installs this app. Its own installer ended without putting it in place.",
                )
                .action(Action::TryAgain)
                .with_log()
                .into());
        }
        Ok(())
    }

    /// Scoop fetches its lists with git, and stops without one when it wants to renew
    /// them. Its own copy, in its own folder, where the computer has none.
    fn have_git(&self, progress: &mut Progress) -> Result<()> {
        if self.git || installed_at(&self.root, "git").is_some() {
            return Ok(());
        }
        // (Without looking for a newer Scoop first, which would need the git.)
        self.scoop(&["install", "--no-update-scoop", "main/git"], progress)?; // (not shown)
        match installed_at(&self.root, "git") {
            Some(_) => Ok(()),
            None => Err(did_not("Scoop could not set up git, which it needs.")),
        }
    }

    /// The version its list has now, from the copy of the list on this computer.
    fn newest(&self, list: &str, name: &str) -> Option<String> {
        let list = self.root.join("buckets").join(list); // (not shown)
        let file = format!("{name}.json");
        let text = [list.join("bucket").join(&file), list.join(&file)] // (not shown)
            .iter()
            .find_map(|file| std::fs::read_to_string(file).ok())?;
        let entry: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        entry.get("version")?.as_str().map(str::to_string) // (not shown)
    }

    /// Is there no program at all in the copy of a list on this computer?
    fn is_empty(&self, list: &str) -> bool {
        let list = self.root.join("buckets").join(list); // (not shown)
        let has = |folder: &Path| {
            let mut inside = std::fs::read_dir(folder).into_iter().flatten().flatten();
            inside.any(|entry| entry.path().extension().is_some_and(|ending| ending == "json"))
        };
        !has(&list.join("bucket")) && !has(&list) // (not shown)
    }

    fn fetch_list(&self, list: &str, progress: &mut Progress) -> Result<()> {
        self.scoop(&["bucket", "add", list], progress)?; // (not shown)
        match self.root.join("buckets").join(list).is_dir() {
            true => Ok(()),
            false => Err(did_not(&format!("Scoop could not fetch its list \"{list}\"."))),
        }
    }

    fn install(&self, http: &dyn Http, cache: &Path, key: &str, progress: &mut Progress) -> Result<()> {
        let (list, name) = parts(key)?;
        self.set_up(http, cache, progress)?;
        self.have_git(progress)?;
        let here = installed_at(&self.root, name);
        // Two of Scoop's lists can have a program of the same name, and it keeps one:
        // asked for the other, it says that it is there already and ends well.
        if let Some((_, Some(other))) =
            here.as_ref().filter(|(_, from)| from.as_deref().is_some_and(|from| from != list))
        {
            return Err(Told::new(format!("Uninstall the {name} you have from Scoop first to install {NAME}."))
                .plain(format!("Uninstall the {name} you have from Scoop first to install this."))
                .detail(format!("It came from Scoop's list \"{other}\". Scoop keeps one app of a name at a time."))
                .into());
        }
        let its_folder = self.root.join("buckets").join(list); // (not shown)
        if !its_folder.is_dir() {
            self.fetch_list(list, progress)?;
        } else if let Err(why) = self.scoop(&["update"], progress) {
            // The lists as they were are as good for an install: what matters is what
            // comes of that. Unless the person stopped it.
            if matches!(why, Error::Cancelled) {
                return Err(why);
            }
            journal::note(format!("Scoop's lists were not renewed: {why}")); // (not shown)
        }
        // A list whose fetching was cut short (the power went) is a folder with nothing in it
        // to install, which Scoop never mends: fetched anew. Any other is left as it is: it
        // may be one the person put there, and without it Scoop updates nothing from it.
        if self.is_empty(list) {
            self.scoop(&["bucket", "rm", list], progress)?; // (not shown)
            self.fetch_list(list, progress)?;
        }
        if self.newest(list, name).is_none() {
            return Err(did_not(&format!("Scoop's list \"{list}\" on this computer does not have it.")));
        }
        match here {
            None => self.scoop(&["install", &format!("{list}/{name}")], progress)?,
            Some(_) => self.scoop(&["update", name], progress)?, // (not shown)
        }
        match (installed_at(&self.root, name), self.newest(list, name)) {
            (None, _) => Err(did_not("Scoop ended without installing it.")),
            (Some((version, _)), Some(newest)) if version != newest => {
                Err(did_not(&format!("Scoop kept version {version}. If the app is open, close it.")))
            }
            _ => Ok(()),
        }
    }

    fn uninstall(&self, name: &str, progress: &mut Progress) -> Result<()> {
        if installed_at(&self.root, name).is_none() {
            return Ok(());
        }
        if !self.program().is_file() {
            return Err(crate::said::for_removal(did_not(
                "Scoop, which installed it, is not on this computer any more.",
            )));
        }
        self.scoop(&["uninstall", name], progress).map_err(crate::said::for_removal)?; // (not shown)
        match installed_at(&self.root, name) {
            None => Ok(()),
            Some(_) => Err(Told::new(format!("{NAME} is still on this device"))
                .detail("Scoop left it in place. If the app is open, close it, then try again.")
                .action(Action::TryAgain)
                .with_log()
                .into()),
        }
    }
}

fn did_not(why: &str) -> Error {
    Told::new(format!("{NAME} could not be installed."))
        .plain("This could not be installed.")
        .detail(why)
        .action(Action::TryAgain)
        .with_log()
        .into()
}

#[cfg(test)]
mod tests;
