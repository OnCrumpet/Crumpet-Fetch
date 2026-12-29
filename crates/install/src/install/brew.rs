//! Installing with Homebrew on Linux. Homebrew is set up the first time by its own
//! installer, in the one folder its ready-built programs work from; the system is asked
//! for the person's password once, to make that folder theirs. After that nothing of it
//! needs an administrator. <https://docs.brew.sh/Homebrew-on-Linux>
//!
//! Homebrew sends counts of what is installed to its makers unless told not to; run from
//! here it is told not to.

use super::{journal, run_program};
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::model::{valid_key, SourceKind};
use crumpet_fetch::source::linuxbrew::{installed_at, is_the_persons, FORMULA, PREFIX};
use crumpet_fetch::told::{Action, Told, NAME};
use std::path::{Path, PathBuf};

/// Homebrew's own installer, from where its website has it.
const INSTALLER: &str = "https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh"; // (not shown)

/// Run as administrator, once: what Homebrew needs from the system's packages where it is
/// missing (the words after the first), then its folder, given to the person (the first
/// word, "1000:1000"; none where it is theirs already). One that is there with something
/// in it is somebody's, and is left. Fixed text.
const MAKE_ROOM: &str = "who=$1; shift; if [ $# -gt 0 ]; then \"$@\" || exit $?; fi; [ -n \"$who\" ] || exit 0; \
    if [ -L /home/linuxbrew ] || [ -n \"$(ls -A /home/linuxbrew 2>/dev/null)\" ]; then exit 3; fi; \
    mkdir -p /home/linuxbrew && chown \"$who\" /home/linuxbrew && chmod 755 /home/linuxbrew"; // (not shown)

type Progress<'a> = dyn FnMut(u64, Option<u64>) -> bool + 'a;
/// Runs a program with these words.
type Run<'a> = dyn Fn(&Path, &[&str], &mut Progress) -> Result<()> + 'a;

struct Brew<'a> {
    prefix: PathBuf,
    /// Where the person's settings are (`~/.config`).
    config: PathBuf,
    elevate: PathBuf,
    /// The system's programs, by name: is this one here?
    has: &'a dyn Fn(&str) -> bool,
    /// On Arch: are other updates waiting (see `os::lists_ahead`)?
    ahead: &'a dyn Fn() -> bool,
    run: &'a Run<'a>,
}

/// Is there a Homebrew of this person's, so that installing with it asks for nothing?
pub(super) fn is_set_up() -> bool {
    let prefix = Path::new(PREFIX);
    cfg!(target_os = "linux") && prefix.join("bin").join("brew").is_file() && is_the_persons(prefix)
    // (not shown)
}

fn lists_ahead() -> bool {
    crate::os::lists_ahead(&crate::os::RealHost)
}

fn run(program: &Path, words: &[&str], progress: &mut Progress) -> Result<()> {
    run_program(program, words, "Homebrew", progress)
}

/// Whose this program is, as `chown` takes it.
fn who() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let me = std::fs::metadata("/proc/self").ok()?;
        Some(format!("{}:{}", me.uid(), me.gid()))
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// Install the formula `name`, or bring it up to date where Homebrew has it already.
pub fn install(http: &dyn Http, dirs: &Dirs, name: &str, progress: &mut Progress) -> Result<()> {
    only_linux()?;
    // (Also where only administrators' programs are: a desktop's PATH may lack it.)
    let has = |name: &str| {
        let folders = dirs.programs.iter().cloned().chain(["/usr/bin", "/bin", "/usr/sbin"].map(PathBuf::from)); // (not shown)
        folders.map(|folder| folder.join(name)).any(|file| file.is_file())
    };
    // (Beside Crumpet's own settings: the folder that holds every program's.)
    let config = dirs.config.parent().unwrap_or(&dirs.config).to_path_buf();
    let (prefix, elevate) = (PathBuf::from(PREFIX), dirs.elevate.clone());
    let brew = Brew { prefix, config, elevate, has: &has, ahead: &lists_ahead, run: &run };
    brew.install(http, &dirs.cache, name, progress)
}

/// Have Homebrew take the formula `name` off.
pub fn uninstall(name: &str) -> Result<()> {
    only_linux()?;
    let nothing = PathBuf::new;
    let (prefix, has) = (PathBuf::from(PREFIX), |_: &str| true);
    let brew = Brew { prefix, config: nothing(), elevate: nothing(), has: &has, ahead: &lists_ahead, run: &run };
    brew.uninstall(name, &mut |_, _| true)
}

fn only_linux() -> Result<()> {
    match cfg!(target_os = "linux") {
        true => Ok(()),
        false => Err(Error::Unsupported("This is only for Linux.".to_string())),
    }
}

/// The command that puts git and curl on this system, by the package manager it has.
fn fetchers(has: &dyn Fn(&str) -> bool) -> Option<Vec<&'static str>> {
    if has("git") && has("curl") {
        return Some(Vec::new());
    }
    // (On a system that is one read-only image these are not there to run, or refuse.)
    let ways: [&[&str]; 4] = [
        &["apt-get", "install", "-y", "git", "curl"],                // (not shown)
        &["dnf", "install", "-y", "git", "curl"],                    // (not shown)
        &["zypper", "--non-interactive", "install", "git", "curl"],  // (not shown)
        &["pacman", "-S", "--needed", "--noconfirm", "git", "curl"], // (not shown)
    ];
    ways.into_iter().find(|way| has(way[0])).map(<[&str]>::to_vec)
}

impl Brew<'_> {
    fn program(&self) -> PathBuf {
        self.prefix.join("bin").join("brew") // (not shown)
    }

    fn brew(&self, words: &[&str], progress: &mut Progress) -> Result<()> {
        let brew = self.program().display().to_string();
        let quietly = ["HOMEBREW_NO_ANALYTICS=1", "HOMEBREW_NO_ENV_HINTS=1", "HOMEBREW_NO_ASK=1", brew.as_str()]; // (not shown)
        (self.run)(Path::new("env"), &[&quietly[..], words].concat(), progress)
    }

    fn set_up(&self, http: &dyn Http, cache: &Path, who: Option<String>, progress: &mut Progress) -> Result<()> {
        // (Also where it is not set up yet: what is put in a folder that others can change
        // is theirs to change before it is run.)
        self.is_not_anothers()?;
        if self.program().is_file() {
            return Ok(());
        }
        journal::note("Setting up Homebrew"); // (not shown)
        let room = self.prefix.parent().unwrap_or(&self.prefix);
        let missing = fetchers(self.has).ok_or_else(|| {
            could_not("Homebrew needs git and curl, and this system has no package manager that can add them.")
        })?;
        let ours = is_ours(room);
        if !ours && std::fs::read_dir(room).is_ok_and(|mut inside| inside.next().is_some()) {
            return Err(anothers());
        }
        if !missing.is_empty() || !ours {
            // On Arch, one package brought in while the rest wait is how a system is
            // broken (see `os::lists_ahead`): the system is updated first.
            if missing.first() == Some(&"pacman") && (self.ahead)() {
                return Err(crate::said::update_first());
            }
            let who = match ours {
                true => String::new(),
                false => who.ok_or_else(|| could_not("This system does not say whose account this is."))?,
            };
            let words = [&["sh", "-c", MAKE_ROOM, "sh", who.as_str()][..], &missing].concat(); // (not shown)
            (self.run)(&self.elevate, &words, progress)?;
        }
        std::fs::create_dir_all(cache)?;
        let script = cache.join(format!("homebrew-install-{}.sh", std::process::id())); // (not shown)
        let done = http.download(INSTALLER, &script, &mut |_, _| true).and_then(|_| {
            let file = script.display().to_string();
            // (It has its folder, and is to ask for nothing more.)
            let words = ["NONINTERACTIVE=1", "HOMEBREW_NO_SUDO=1", "HOMEBREW_NO_ANALYTICS=1", "bash", file.as_str()]; // (not shown)
            (self.run)(Path::new("env"), &words, progress)
        });
        let _ = std::fs::remove_file(&script);
        done?;
        if !self.program().is_file() {
            return Err(could_not("Its own installer ended without putting it in place."));
        }
        self.is_not_anothers()?;
        self.name_its_folder();
        Ok(())
    }

    /// Nothing of another account's Homebrew is run: it could be anything.
    fn is_not_anothers(&self) -> Result<()> {
        match is_the_persons(&self.prefix) {
            true => Ok(()),
            false => Err(anothers()),
        }
    }

    /// A terminal finds what Homebrew installs only where its folder is among those that
    /// programs are looked for in. Said in a file of its own, which the session reads as
    /// the person signs in, and not in the settings of their shell. After the system's
    /// folders: what the system has itself stays what is run.
    fn name_its_folder(&self) {
        let folder = self.config.join("environment.d"); // (not shown)
        let file = folder.join("60-homebrew.conf"); // (not shown)
        let prefix = self.prefix.display();
        let text = format!(
            "# Programs installed with Homebrew, for terminals. Written by Crumpet Market.\nPATH=\"${{PATH}}:{prefix}/bin:{prefix}/sbin\"\n" // (not shown)
        );
        if file.exists() {
            return;
        }
        if let Err(why) = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&file, text)) {
            let line = format!("Homebrew's folder was not named to the session: {why}"); // (not shown)
            journal::note(line);
        }
    }

    fn install(&self, http: &dyn Http, cache: &Path, name: &str, progress: &mut Progress) -> Result<()> {
        if !valid_key(SourceKind::Homebrew, &format!("{FORMULA}{name}")) {
            return Err(Error::Unsupported(format!("\"{name}\" is not the name of a formula.")));
            // (not shown)
        }
        self.set_up(http, cache, who(), progress)?;
        // (`--formula`: a Mac app can have the same name.)
        let before = installed_at(&self.prefix, name);
        match before {
            None => self.brew(&["install", "--formula", name], progress)?,
            Some(_) => self.brew(&["upgrade", "--formula", name], progress)?, // (not shown)
        }
        match installed_at(&self.prefix, name) {
            None => Err(crate::said::not_installed("Homebrew", "nothing was installed")),
            // It ends well too having left one as it was: one that somebody told it to keep
            // ("pinned"). Asked whether it is outdated, it ends badly where it is.
            Some(now) if before.as_ref() == Some(&now) => match self.brew(&["outdated", "--formula", name], progress) {
                Err(Error::Cancelled) => Err(Error::Cancelled),
                Err(_) => {
                    let why = format!("it kept version {now}. It may have been told to keep it.");
                    Err(crate::said::not_installed("Homebrew", &why))
                }
                Ok(()) => Ok(()),
            },
            Some(_) => Ok(()),
        }
    }

    fn uninstall(&self, name: &str, progress: &mut Progress) -> Result<()> {
        if installed_at(&self.prefix, name).is_none() {
            return Ok(());
        }
        self.is_not_anothers().map_err(crate::said::for_removal)?;
        self.brew(&["uninstall", "--formula", name], progress).map_err(crate::said::for_removal)?;
        match installed_at(&self.prefix, name) {
            None => Ok(()),
            Some(_) => Err(crate::said::still_there()),
        }
    }
}

/// Can this program write there?
fn is_ours(folder: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(folder.as_os_str().as_bytes());
        // Safe: a path that ends in a nul, read and not kept.
        path.is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) } == 0)
    }
    #[cfg(not(unix))]
    folder.is_dir()
}

fn anothers() -> Error {
    could_not("Its folder, /home/linuxbrew, belongs to another account on this computer.")
}

fn could_not(why: &str) -> Error {
    Told::new(format!("Homebrew could not be set up, so {NAME} was not installed."))
        .plain("Homebrew could not be set up, so nothing was installed.")
        .detail(why)
        .action(Action::TryAgain)
        .with_log()
        .into()
}

#[cfg(test)]
mod tests;
