//! Apps that were open while they were updated. An open program goes on as the version
//! it was started in, whatever has since been put in its place: the update is only
//! felt once it is closed and opened again. This tells which of the apps just updated
//! are still open as they were, and asks one to close, so that a client can offer to
//! restart it.
//!
//! On Linux alone, from what the system says of the programs that are running
//! (`/proc`). Elsewhere nothing is ever found: Windows does not let a file be replaced
//! while its program runs, so the installer has it closed first.
//!
//! What counts as an app that is still its old version:
//!
//! | Installed as | Known by |
//! | --- | --- |
//! | Flatpak | the commit `flatpak ps` says it runs is not the one in place |
//! | AppImage | it runs from the file of the version before |
//! | archive | it runs from the folder it was unpacked into, since before the update |
//! | package | its program's file was replaced: Linux then calls it "(deleted)" |
//!
//! Not found: a Windows program run through Wine or Proton, and a package's program
//! that is itself run by another (Java) without its menu entry naming the file.

use crate::os::Host;
use crumpet_fetch::library::InstalledApp;
use crumpet_fetch::model::{AppId, SourceKind};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How an app that was just updated is known among the programs that are running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Known {
    /// Flatpak runs it, under this name.
    Flatpak(String),
    /// A file of its own: where the version before was, and where this one is.
    File { before: PathBuf, now: PathBuf },
    /// The system's package manager keeps it, and this menu entry starts it.
    Package { id: AppId, entry: PathBuf },
}

impl Known {
    /// How an app in a client's library is known, from its entry before the update and
    /// after it. `None` for one that is not an open program of its own (a website, a
    /// game Steam runs) and for one that was not here before: nothing old is open.
    pub fn of(before: Option<&InstalledApp>, now: &InstalledApp) -> Option<Known> {
        let before = before?;
        if let Some(app) = now.id.strip_prefix("flathub:") {
            return Some(Known::Flatpak(app.to_string()));
        }
        if let Some((_, app)) = now.id.strip_prefix("flatpak:").and_then(|key| key.split_once('/')) {
            return Some(Known::Flatpak(app.to_string()));
        }
        if !now.flatpak.is_empty() {
            return Some(Known::Flatpak(now.flatpak.clone()));
        }
        // Only a file that is itself the program: not a download, nor a game's folder.
        let path = |app: &InstalledApp| {
            let own = app.store_managed || !app.found_at.is_empty();
            app.path.as_ref().filter(|_| own).map(PathBuf::from)
        };
        Some(Known::File { before: path(before)?, now: path(now)? })
    }
}

/// An app that was just updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Updated {
    pub known: Known,
    /// When its update had gone in, in seconds since 1970: what was started later is
    /// the new version.
    pub at: u64,
}

/// One running program. Its number is given again to another once it has ended, so
/// when it started is kept beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Process {
    pid: u32,
    started: u64,
}

/// An app that is open in the version it had before its update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    /// The programs to ask: the app itself, which closes what it started.
    ask: Vec<Process>,
    /// Everything that is the app's.
    all: Vec<Process>,
}

/// What `/proc` says of one program.
struct Seen {
    process: Process,
    parent: u32,
    /// Its file, without the "(deleted)"; `None` for another user's.
    exe: Option<String>,
    /// Its file is no longer the one at that place.
    replaced: bool,
}

/// Every program that is running, but not this one, nor any that has ended and only
/// waits to be asked how.
fn running(host: &dyn Host) -> Vec<Seen> {
    let pids = host.list("/proc").into_iter().filter_map(|name| name.parse::<u32>().ok());
    pids.filter(|pid| *pid != std::process::id()).filter_map(|pid| look(host, pid)).collect()
}

fn look(host: &dyn Host, pid: u32) -> Option<Seen> {
    let stat = host.read(&format!("/proc/{pid}/stat"))?;
    // "123 (its name) S 1 …": the name may hold anything, a bracket too.
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    if matches!(*fields.first()?, "Z" | "X") {
        return None;
    }
    let link = host.link(&format!("/proc/{pid}/exe"));
    let gone = " (deleted)"; // (not shown)
    let replaced = link.as_ref().is_some_and(|exe| exe.ends_with(gone));
    Some(Seen {
        process: Process { pid, started: fields.get(19)?.parse().ok()? },
        parent: fields.get(1)?.parse().ok()?,
        exe: link.map(|exe| exe.strip_suffix(gone).map(String::from).unwrap_or(exe)),
        replaced,
    })
}

/// How many times a second the system counts, in what it says of when a program started.
fn ticks() -> u64 {
    #[cfg(unix)]
    {
        // SAFETY: asks for a number, and changes nothing.
        let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        if let Some(ticks) = u64::try_from(ticks).ok().filter(|ticks| *ticks > 0) {
            return ticks;
        }
    }
    100
}

/// The apps of `updated` that are still open as they were before, by their place in it.
pub fn still_open(host: &dyn Host, flatpak_roots: &[PathBuf], updated: &[Updated]) -> Vec<(usize, Open)> {
    if updated.is_empty() || !cfg!(any(target_os = "linux", test)) {
        return Vec::new();
    }
    let seen = running(host);
    // When the machine started, which every program's start is counted from.
    let boot = host.read("/proc/stat").and_then(|text| {
        let line = text.lines().find_map(|line| line.strip_prefix("btime "))?; // (not shown)
        line.trim().parse::<u64>().ok()
    });
    let before = |program: &Seen, at: u64| boot.is_some_and(|boot| boot + program.process.started / ticks() < at);
    let flatpaks = match updated.iter().any(|app| matches!(app.known, Known::Flatpak(_))) {
        true => old_flatpaks(host, flatpak_roots),
        false => Vec::new(),
    };
    let packages: Vec<&AppId> = updated
        .iter()
        .filter_map(|app| match &app.known {
            Known::Package { id, .. } => Some(id),
            _ => None,
        })
        .collect();
    let owners = owners(host, &seen, &packages);
    let open = |app: &Updated| match &app.known {
        Known::Flatpak(id) => {
            let boxes: Vec<u32> = flatpaks.iter().filter(|(app, _)| app == id).map(|(_, pid)| *pid).collect();
            let ask: Vec<Process> = boxes.iter().flat_map(|pid| the_app_in(&seen, *pid, 0)).collect();
            let all = seen.iter().map(|p| p.process).filter(|p| ask.contains(p) || boxes.contains(&p.pid)).collect();
            Open { ask, all }
        }
        Known::File { before: old, now } => {
            let opened = opened_up(host, &seen, old);
            tops(&seen, |program| {
                (old != now || before(program, app.at))
                    && runs_from(host, program, old, &opened)
                    && !holds_open(program, old)
            })
        }
        Known::Package { id, entry } => {
            let Some(started) = Entry::read(host, entry) else { return Open { ask: vec![], all: vec![] } };
            tops(&seen, |program| {
                let Some(exe) = &program.exe else { return false };
                let its_file = program.replaced
                    && (owners.iter().any(|(file, owner)| file == exe && *owner == id.key) || started.beside(exe));
                (its_file || (before(program, app.at) && started.script_of(host, program)))
                    && !of_the_desktop(host, program)
            })
        }
    };
    updated.iter().map(open).enumerate().filter(|(_, open)| !open.ask.is_empty()).collect()
}

/// Ask an app to close and wait for it, `within` at most. True once it has: only then
/// is the new version to be started, since many apps, started again, only call up the
/// copy that is open. It is never forced to: what is not saved would be lost.
pub fn close(host: &dyn Host, open: &Open, within: Duration) -> bool {
    let there = |process: &Process| look(host, process.pid).is_some_and(|seen| seen.process == *process);
    let gone = |all: &[Process], within: Duration| {
        let started = Instant::now();
        loop {
            if !all.iter().any(there) {
                return true;
            }
            if started.elapsed() >= within {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    open.ask.iter().filter(|process| there(process)).for_each(|process| host.ask_to_close(process.pid));
    if !gone(&open.ask, within) {
        return false;
    }
    // What it had started goes with it, a moment later. Not waited for long: one that
    // stays does not keep the app from opening again.
    gone(&open.all, within.min(Duration::from_secs(3)));
    true
}

/// The programs that are the app's, and those of them no other of them started.
fn tops(seen: &[Seen], its: impl Fn(&Seen) -> bool) -> Open {
    let its: Vec<&Seen> = seen.iter().filter(|program| its(program)).collect();
    let pids: HashSet<u32> = its.iter().map(|program| program.process.pid).collect();
    Open {
        ask: its.iter().filter(|program| !pids.contains(&program.parent)).map(|program| program.process).collect(),
        all: its.iter().map(|program| program.process).collect(),
    }
}

/// The Flatpaks that run another build than the one in place: each app's name, and the
/// first program in its sandbox.
fn old_flatpaks(host: &dyn Host, roots: &[PathBuf]) -> Vec<(String, u32)> {
    let asked = ["ps", "--columns=application,arch,branch,commit,child-pid"];
    let Ok(said) = host.run_briefly("flatpak", &asked, 10) else { return Vec::new() };
    let old = |line: &str| {
        let mut parts = line.split('\t').map(str::trim);
        let (app, arch, branch, runs) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let pid = parts.next()?.parse().ok()?;
        // Installed for everyone, for this person, or both.
        let places = roots.iter().map(|root| root.join("app").join(app).join(arch).join(branch).join("active"));
        let there: Vec<String> = places.filter_map(|place| host.link(&place.to_string_lossy())).collect();
        // (`flatpak ps` gives a commit's first letters. None in place: it was removed.)
        let new = runs.is_empty() || there.is_empty() || there.iter().any(|commit| commit.starts_with(runs));
        (!new).then(|| (app.to_string(), pid))
    };
    said.stdout.lines().filter_map(old).collect()
}

/// What only starts an app in its sandbox and waits for it. Asked to close, one of
/// these goes at once, and Flatpak then ends the app with no word to it.
const STARTERS: [&str; 6] = ["bwrap", "sh", "bash", "dash", "busybox", "zypak-helper"];

/// The app itself, among what runs in the sandbox that `pid` is the first program of.
fn the_app_in(seen: &[Seen], pid: u32, depth: usize) -> Vec<Process> {
    let Some(program) = seen.iter().find(|program| program.process.pid == pid) else { return Vec::new() };
    let file = program.exe.as_deref().and_then(|exe| exe.rsplit('/').next());
    // (The sandbox's first program does not always say what it is.)
    let starter = depth == 0 || file.is_some_and(|file| STARTERS.contains(&file));
    let inside = seen.iter().filter(|other| other.parent == pid && other.process.pid != pid);
    match starter && depth < 16 {
        true => inside.flat_map(|other| the_app_in(seen, other.process.pid, depth + 1)).collect(),
        false => vec![program.process],
    }
}

/// Does this program run from the file `old`: the program itself, one out of the
/// AppImage that file is, or out of the folder it was unpacked into?
fn runs_from(host: &dyn Host, program: &Seen, old: &Path, opened: &[PathBuf]) -> bool {
    let Some(exe) = &program.exe else { return false };
    let unpacked = old.parent().filter(|folder| folder.extension().is_some_and(|end| end == "AppDir"));
    if let Some(folder) = unpacked {
        return Path::new(exe).starts_with(folder);
    }
    // One unpacked from an archive: anything in its folder, where the version before is
    // moved to while its files are taken over.
    if let Some(folder) = old.parent().filter(|_| crate::install::unpacked::is_launcher(old)) {
        return Path::new(exe).starts_with(folder);
    }
    // An AppImage tells what it starts where its file is and where it is opened up. A
    // program of somebody else's, started from the app, is told so too: it is not the
    // app's, and does not run from there.
    let said = host.read(&format!("/proc/{}/environ", program.process.pid)).unwrap_or_default();
    let told = |name: &str| said.split('\0').find_map(|var| var.strip_prefix(name)?.strip_prefix('='));
    if let (Some(file), Some(opened)) = (told("APPIMAGE"), told("APPDIR")) {
        return Path::new(file) == old && !opened.is_empty() && Path::new(exe).starts_with(opened);
    }
    if opened.iter().any(|folder| Path::new(exe).starts_with(folder)) {
        return true;
    }
    Path::new(exe) == old
}

/// Where the AppImage `old` is opened up, by the system's list of what is mounted. What an
/// AppImage tells its program is not always there to be read: those made with Electron
/// write over it as they start. The list has the file's name alone, so it only counts
/// while the very file is running.
/// [Seen with Crumpet Browser 0.5.2: "fuse.Crumpet-Browser-x86_64.AppImage".]
fn opened_up(host: &dyn Host, seen: &[Seen], old: &Path) -> Vec<PathBuf> {
    let name = old.file_name().unwrap_or_default().to_string_lossy();
    if !seen.iter().any(|program| holds_open(program, old)) {
        return Vec::new();
    }
    let kind = format!("fuse.{}", name.replace(' ', "\\040")); // (not shown)
    let mounts = host.read("/proc/self/mountinfo").unwrap_or_default();
    let folder = |line: &str| {
        let (place, what) = line.split_once(" - ")?;
        let place = place.split(' ').nth(4)?;
        (what.split(' ').next()? == kind).then(|| PathBuf::from(place.replace("\\040", " ")))
    };
    mounts.lines().filter_map(folder).collect()
}

/// Is this the part of an AppImage that keeps it opened up, rather than the app in it?
/// It ends with the app: ended first, it would take the files from under it.
fn holds_open(program: &Seen, old: &Path) -> bool {
    program.exe.as_deref().map(Path::new) == Some(old)
        && old.extension().is_some_and(|end| end.eq_ignore_ascii_case("appimage"))
}

/// Which of these packages each replaced program that is running belongs to.
fn owners(host: &dyn Host, seen: &[Seen], packages: &[&AppId]) -> Vec<(String, String)> {
    let mut files: Vec<&String> = seen.iter().filter(|p| p.replaced).filter_map(|p| p.exe.as_ref()).collect();
    files.sort();
    files.dedup();
    let mut found = Vec::new();
    let tool = |tool: fn(&SourceKind) -> bool| packages.iter().any(|id| tool(&id.source));
    let mut ask = |program: &str, args: &[&str], name: fn(&str) -> Vec<String>| {
        for file in &files {
            let args: Vec<&str> = args.iter().copied().chain([file.as_str()]).collect();
            if let Some(said) = host.run_briefly(program, &args, 10).ok().filter(|said| said.code == 0) {
                found.extend(name(&said.stdout).into_iter().map(|owner| (file.to_string(), owner)));
            }
        }
    };
    let as_said = |said: &str| said.lines().map(|line| line.trim().to_string()).collect();
    if tool(|source| matches!(source, SourceKind::Pacman | SourceKind::Aur)) {
        ask("pacman", &["-Qoq"], as_said);
    }
    if tool(|source| matches!(source, SourceKind::Apt)) {
        // "harbor:amd64, harbor-common: /usr/bin/harbor"
        ask("dpkg-query", &["-S"], |said| {
            let packages =
                said.lines().filter(|line| !line.starts_with("diversion ")).filter_map(|l| l.rsplit_once(": ")); // (not shown)
            let name = |package: &str| package.trim().split(':').next().unwrap_or_default().to_string();
            packages.flat_map(|(names, _)| names.split(',').map(name).collect::<Vec<_>>()).collect()
        });
    }
    if tool(|source| matches!(source, SourceKind::Dnf | SourceKind::Zypper)) {
        ask("rpm", &["-qf", "--queryformat", "%{NAME}\\n"], as_said);
    }
    if tool(|source| matches!(source, SourceKind::Apk)) {
        ask("apk", &["info", "--who-owns", "-q"], as_said);
    }
    found
}

/// The folders where every program is linked from: being in one says nothing of whose
/// a file is.
const SHARED: [&str; 7] = ["/usr/bin", "/bin", "/usr/local/bin", "/usr/sbin", "/usr/lib", "/usr/lib64", "/usr/libexec"];

/// What an app's menu entry starts: the file, once every link has been followed.
struct Entry {
    program: PathBuf,
}

impl Entry {
    /// `None` for an entry that starts nothing, and for the settings and tools of the
    /// system itself: closing a panel or a terminal to open it again would take the
    /// desktop, or what is being done in it, along.
    fn read(host: &dyn Host, entry: &Path) -> Option<Entry> {
        let text = host.read(&entry.to_string_lossy())?;
        let kinds = text.lines().find_map(|line| line.trim().strip_prefix("Categories=")).unwrap_or_default();
        if kinds.split(';').any(|kind| matches!(kind.trim(), "System" | "Settings")) {
            return None;
        }
        let (named, _) = crumpet_fetch::source::system::menu_entry_command(&text)?;
        let mut program = match named.starts_with('/') {
            true => PathBuf::from(&named),
            false => {
                let places = ["/usr/local/bin", "/usr/bin", "/bin"].map(|folder| Path::new(folder).join(&named));
                places.iter().find(|place| host.exists(&place.to_string_lossy())).unwrap_or(&places[1]).clone()
            }
        };
        for _ in 0..8 {
            let Some(to) = host.link(&program.to_string_lossy()) else { break };
            program = tidy(&program.parent().unwrap_or(Path::new("/")).join(to));
        }
        Some(Entry { program })
    }

    /// Is this file in the app's own folder? (LibreOffice's program is in another
    /// package than its menu entries.)
    fn beside(&self, exe: &str) -> bool {
        let folder = self.program.parent();
        folder.is_some_and(|folder| !SHARED.iter().any(|shared| Path::new(shared) == folder))
            && Path::new(exe).parent() == folder
    }

    /// An app that is a script is run by another program (Python), which is what the
    /// system names: the script is the first thing that program was given.
    fn script_of(&self, host: &dyn Host, program: &Seen) -> bool {
        let given = host.read(&format!("/proc/{}/cmdline", program.process.pid)).unwrap_or_default();
        let script = given.split('\0').skip(1).find(|word| !word.starts_with('-')).unwrap_or_default();
        let itself = program.exe.as_deref().map(Path::new) == Some(self.program.as_path());
        if itself || !script.starts_with('/') {
            return false;
        }
        let to = host.link(script).map(|to| tidy(&Path::new(script).parent().unwrap_or(Path::new("/")).join(to)));
        Path::new(script) == self.program || to.is_some_and(|to| to == self.program)
    }
}

/// `/usr/bin/../lib/app` as `/usr/lib/app`.
fn tidy(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => drop(plain.pop()),
            other => plain.push(other),
        }
    }
    plain
}

/// Is this a part of the desktop itself (its shell, its panel), by the group the system
/// runs it in? Closing one of those would take the desktop away.
fn of_the_desktop(host: &dyn Host, program: &Seen) -> bool {
    let group = host.read(&format!("/proc/{}/cgroup", program.process.pid)).unwrap_or_default();
    group.contains("/session.slice/") // (not shown)
}

#[cfg(test)]
mod tests;
