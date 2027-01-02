//! Installing Crumpet OS beside the Linux that is running, without a USB stick.
//!
//! What can be done with which disk, and doing it, is Crumpet OS's own installer's, which is
//! inside the file that was fetched ([`crumpet_fetch::crumpet_os`] says which). This opens that
//! file with the person's password, asked for once ([`Installer::open`]), passes on what it
//! says of the disks ([`Session::look`], [`Look::ways`]), and then what the person chose
//! ([`Session::start`]). Everything before that only looks.
//!
//! Once it writes it goes on to the end, also if the store is closed: it can't be stopped
//! half way, and writes down how far it is where the store finds it again
//! ([`Installer::state`]), until the computer is restarted.
//!
//! [Written to Crumpet OS's `docs/FROM-MARKET.md`.]

use crumpet_fetch::crumpet_os::Image;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::{Action, Told};
use serde::Deserialize;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What runs as root (see there).
const SCRIPT: &str = include_str!("new_system.sh");
/// Where it writes down how far it is.
const STATE_IN: &str = "/run/crumpet-new-system";
const GB: u64 = 1 << 30;

/// The folder its file is kept in once it was fetched.
pub(crate) fn folder(cache: &Path) -> PathBuf {
    cache.join("systems") // (not shown)
}

/// Where the file of this image is, if all of it is here.
pub fn fetched(cache: &Path, image: &Image) -> Option<PathBuf> {
    let file = folder(cache).join(crate::install::safe_file_name(&image.file));
    std::fs::metadata(&file).is_ok_and(|meta| meta.is_file() && meta.len() == image.bytes).then_some(file)
}

/// Keeps the file that was just fetched (`staged`) as `dest`, and no other.
pub(crate) fn keep(cache: &Path, staged: &Path, dest: &Path) -> std::io::Result<()> {
    std::fs::rename(staged, dest)?;
    empty(cache, Some(dest));
    Ok(())
}

/// Throws the file that was kept away, and what was there of another: it is gigabytes, and of
/// no use once Crumpet OS was removed.
pub fn forget(cache: &Path) {
    empty(cache, None);
}

fn empty(cache: &Path, but: Option<&Path>) {
    let folder = folder(cache);
    for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // (What is being fetched just now, also by another Crumpet app, is somebody's,
        // with its `.part`, and the lock that says so.)
        let fetched = name.split_once(".download").map(|(name, _)| folder.join(format!("{name}.download")));
        let coming = fetched.is_some_and(|file| crumpet_fetch::http::being_fetched(&file));
        if !coming && but != Some(&entry.path()) && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The way to the installer on this computer, or a made-up one.
pub struct Installer {
    state_in: PathBuf,
    /// What starts the script, which comes after it with `-c`.
    with: Vec<String>,
    /// Said to the script before it begins: a test's stand-ins for what only root can do.
    before: String,
    /// A demo's: what it would find, and how far it is.
    made_up: Option<Arc<Mutex<MadeUp>>>,
}

struct MadeUp {
    /// Crumpet OS is beside it by now.
    there: bool,
    state: Option<State>,
}

impl Installer {
    /// `elevate` is what asks for the password, and then runs what comes after it as root:
    /// `pkexec`, or what a client has in its place (see `Dirs::elevate`).
    pub fn here(elevate: &Path) -> Installer {
        // (In mounts of its own, which are seen nowhere else and go when it ends.)
        let in_its_own = ["unshare", "--mount", "--propagation", "private", "sh"]; // (not shown)
                                                                                   // (The first thing that runs as root says so. What ends without a word before that was
                                                                                   // the password, and what ends after it is something else, with the same numbers.)
        let mut with = vec!["sh", "-c", "echo '{}'; exec \"$@\"", "sh"]; // (not shown)
                                                                         // (What systemd counts among a person's own programs it ends when they log out, also
                                                                         // where it runs as root.)
        if Path::new("/run/systemd/system").is_dir() {
            // (Without a name of its own, the system's list calls it by the whole script.)
            let scope = ["--scope", "--quiet", "--collect", "--slice=system.slice"]; // (not shown)
            with.extend(["systemd-run", "--description=Crumpet OS's installer"]); // (not shown)
            with.extend(scope);
            let help = Command::new("systemd-run").arg("--help").output(); // (not shown)
            with.extend(as_it_is(&String::from_utf8_lossy(&help.map(|help| help.stdout).unwrap_or_default())));
        }
        with.extend(in_its_own);
        Installer {
            state_in: STATE_IN.into(),
            with: std::iter::once(elevate.to_string_lossy().into_owned())
                .chain(with.into_iter().map(str::to_string))
                .collect(),
            before: String::new(),
            made_up: None,
        }
    }

    /// A demo's, which changes nothing: a computer with one disk, and Fedora on it.
    pub fn made_up() -> Installer {
        Installer {
            made_up: Some(Arc::new(Mutex::new(MadeUp { there: false, state: None }))),
            ..Installer::here(Path::new(""))
        }
    }

    /// As though the computer had been started anew, where this is a demo's: nothing was done
    /// since then. Says whether it is one.
    pub fn starts_anew(&self) -> bool {
        let Some(made_up) = &self.made_up else { return false };
        made_up.lock().unwrap().state = None;
        true
    }

    /// What a demo's says of its disks.
    fn made_up_look(there: bool) -> String {
        let shrink = serde_json::json!({ "why": "", "least": 33 * GB, "most": 288 * GB, "encrypted": true });
        let name = "Fedora Linux 45 (KDE Plasma)"; // (not shown)
        let running = serde_json::json!({ "name": name, "shrink": shrink,
            "back": if there { 100 * GB } else { 0 } });
        let disk = serde_json::json!({ "id": "/dev/nvme0n1", "name": "Larkspur NVMe 512", "size": 512 * GB, // (not shown)
            "has": ["Linux"], "parts": [{}], "seen": "made-up", "why": "used", "beside": "room", "running": running });
        serde_json::json!({ "secure_boot": false, "disks": [disk] }).to_string()
    }

    /// Opens what is in `file`. Asks for the password, unpacks the file where only root can
    /// write and compares it with what its maker signed, which takes a minute or more: `tell`
    /// is told how far that is, in percent, and answers whether to go on.
    pub fn open(&self, file: &Path, image: &Image, tell: &mut dyn FnMut(u8) -> bool) -> Result<Session> {
        if let Some(made_up) = &self.made_up {
            for percent in [20, 60, 100] {
                if !tell(percent) {
                    return Err(Error::Cancelled);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            return Ok(Session { made_up: Some(made_up.clone()), running: None });
        }
        let (program, more) = self.with.split_first().expect("something that starts it"); // (not shown)
        let mut command = Command::new(program);
        command.args(more).args(["-c", &format!("{}{SCRIPT}", self.before), "crumpet"]); // (not shown)
        command.arg(file).arg(image.unpacked.to_string()).arg(&image.unpacked_sha256);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        // (Ctrl-C in the terminal the store was started from is not meant for this.)
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn()?;
        let (send, lines) = channel();
        let said = child.stdout.take().expect("it was given a pipe"); // (not shown)
        let ending = Arc::new(AtomicBool::new(false));
        let over = ending.clone();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(said).lines() {
                let Ok(line) = line else { break };
                // (With this the pipe is closed, which the script notices while it unpacks.)
                if over.load(Ordering::Relaxed) || send.send(line).is_err() {
                    break;
                }
            }
        });
        let asks = child.stdin.take();
        let mut session =
            Session { made_up: None, running: Some(Running { child, asks, lines, first: None, begun: false, ending }) };
        let whole = image.unpacked.max(1);
        // (Somebody can go away while the password is asked for, and that question goes too.)
        while !session.says_something() {
            if !tell(0) {
                #[cfg(unix)]
                if let Some(running) = &session.running {
                    // (With what it started, such as what asks for the password. What runs as
                    // root by now does not hear it, and ends once nobody listens.)
                    // SAFETY: a signal to the group that was made for it above.
                    unsafe { libc::kill(-(running.child.id() as i32), libc::SIGTERM) };
                }
                return Err(Error::Cancelled);
            }
        }
        loop {
            match session.hear()? {
                Heard { unpacked: Some(bytes), .. } => {
                    // (Dropped, the session ends the script, which takes its files away.)
                    if !tell((bytes.min(whole) * 100 / whole) as u8) {
                        return Err(Error::Cancelled);
                    }
                }
                Heard { ready: true, .. } => return Ok(session),
                Heard { failed: Some(why), .. } => {
                    // (It is asked to be downloaded again, which one that is there is not.)
                    if why == "differs" {
                        let _ = std::fs::remove_file(file);
                    }
                    return Err(not_opened(&why));
                }
                _ => {}
            }
        }
    }

    /// How far an installation is or how it ended, since the computer was started. `None`:
    /// there was none.
    pub fn state(&self) -> Option<State> {
        if let Some(made_up) = &self.made_up {
            return made_up.lock().unwrap().state.clone();
        }
        // (In this order: it lets go only after it wrote down how it ended.)
        let held = held(&self.state_in.join("lock"));
        let text = std::fs::read_to_string(self.state_in.join("state")).ok()?;
        read_state(&text, held)
    }

    /// Waits until it has ended, telling how far it is whenever that changes.
    pub fn follow(&self, tell: &mut dyn FnMut(&State)) -> Option<State> {
        let mut before = None;
        loop {
            let now = self.state();
            if now != before {
                now.iter().for_each(&mut *tell);
                before = now.clone();
            }
            match now {
                Some(State::Working { .. }) => std::thread::sleep(Duration::from_millis(250)),
                ended => return ended,
            }
        }
    }
}

/// Newer versions of `systemd-run`, by what they say of themselves (`help`), put the
/// environment's variables into what they start, and the script has such words of its own. The
/// older ones do not know how to be told not to.
fn as_it_is(help: &str) -> Option<&'static str> {
    help.contains("--expand-environment").then_some("--expand-environment=no") // (not shown)
}

/// Is somebody installing just now? (The lock can be asked about by everyone.)
#[cfg(unix)]
fn held(lock: &Path) -> bool {
    use std::os::fd::AsRawFd;
    let Ok(file) = std::fs::File::open(lock) else { return false };
    // SAFETY: a file that is open here, and let go again when it is closed just after.
    unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) != 0 }
}

#[cfg(not(unix))]
fn held(_: &Path) -> bool {
    false
}

/// A line of the script's own.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Heard {
    unpacked: Option<u64>,
    ready: bool,
    working: bool,
    answered: bool,
    failed: Option<String>,
}

/// Why it could not be opened, in words.
fn not_opened(why: &str) -> Error {
    match why {
        "busy" => Told::new("Crumpet OS's installer is open already.").into(),
        "room" => Told::new("There isn't enough free space to unpack Crumpet OS.").into(),
        "differs" => {
            Told::new("The downloaded file isn't what Crumpet OS's makers published. Download it again.").into()
        }
        _ => Told::new("Crumpet OS's installer couldn't be opened on this system.")
            .detail("Nothing was changed. It can still be installed from a USB stick.")
            .into(),
    }
}

struct Running {
    child: Child,
    asks: Option<ChildStdin>,
    lines: Receiver<String>,
    /// The first line, taken off `lines` to see whether there is one.
    first: Option<String>,
    /// It has said something. Before that, only what asks for the password was at work.
    begun: bool,
    ending: Arc<AtomicBool>,
}

/// The installer, open: it can be asked until this is dropped. Dropped before something was
/// started, everything it put down is taken away again.
pub struct Session {
    made_up: Option<Arc<Mutex<MadeUp>>>,
    running: Option<Running>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(mut running) = self.running.take() {
            running.ending.store(true, Ordering::Relaxed);
            drop(running.asks.take());
            // (Waited for elsewhere: an installation goes on for minutes.)
            std::thread::spawn(move || running.child.wait());
        }
    }
}

impl Session {
    /// The next line that is the script's. An error where there are no more.
    fn hear(&mut self) -> Result<Heard> {
        let line = self.line()?;
        Ok(serde_json::from_str(&line).unwrap_or_default())
    }

    /// Has it said anything, or ended? Waits for it a moment.
    fn says_something(&mut self) -> bool {
        let Some(running) = self.running.as_mut() else { return true };
        match running.lines.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => running.first = Some(line),
            Err(RecvTimeoutError::Disconnected) => {}
            Err(RecvTimeoutError::Timeout) => return false,
        }
        true
    }

    fn line(&mut self) -> Result<String> {
        let Some(running) = self.running.as_mut() else { return Err(not_opened("")) };
        if let Some(line) = running.first.take().or_else(|| running.lines.recv().ok()) {
            running.begun = true;
            return Ok(line);
        }
        match running.child.wait().ok().and_then(|ended| ended.code()) {
            _ if running.begun => Err(not_opened("")),
            Some(126) => Err(crate::said::password_not_given_for_system()),
            // (`sudo`, which asks on a TV, ends with 1 after a third wrong password.)
            Some(127 | 1) => Err(crate::said::password_refused_for_system()),
            _ => Err(not_opened("")),
        }
    }

    fn ask(&mut self, what: &str, request: &serde_json::Value) -> Result<()> {
        let asks = self.running.as_mut().and_then(|running| running.asks.as_mut()).ok_or_else(|| not_opened(""))?;
        // (JSON written like this has no line breaks of its own.)
        writeln!(asks, "{what} {request}").and_then(|_| asks.flush()).map_err(|_| not_opened(""))
    }

    /// What is on the disks, and what can be done with each. Changes nothing.
    pub fn look(&mut self) -> Result<Look> {
        let made_up = self.made_up.as_ref().map(|made_up| Installer::made_up_look(made_up.lock().unwrap().there));
        let answer = match made_up {
            Some(look) => look,
            None => {
                self.ask("look", &serde_json::json!({ "do": "look" }))?;
                let mut answer = String::new();
                loop {
                    let line = self.line()?;
                    if serde_json::from_str::<Heard>(&line).is_ok_and(|heard| heard.answered) {
                        break answer;
                    }
                    answer = line;
                }
            }
        };
        serde_json::from_str(&answer).map_err(|_| {
            Told::new("This computer's disks couldn't be looked at.").detail(answer).action(Action::TryAgain).into()
        })
    }

    /// Begins what the person chose, after they were asked once more. From here on it goes on
    /// to the end: see [`Installer::state`].
    pub fn start(&mut self, work: &Work) -> Result<()> {
        if let Some(made_up) = &self.made_up {
            made_up_work(made_up.clone(), work.doing());
            return Ok(());
        }
        self.ask(work.doing().word(), &work.request())?;
        while !self.hear()?.working {}
        Ok(())
    }
}

/// A demo's: as it would go, in a few seconds.
fn made_up_work(made_up: Arc<Mutex<MadeUp>>, doing: Doing) {
    let set = |made_up: &Mutex<MadeUp>, state| made_up.lock().unwrap().state = Some(state);
    set(&made_up, State::Working { doing, at: At::Shrinking, percent: 0 });
    std::thread::spawn(move || {
        for at in [At::Shrinking, At::Writing, At::Checking, At::Starting] {
            for percent in [0, 30, 65, 100] {
                set(&made_up, State::Working { doing, at, percent });
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        made_up.lock().unwrap().there = doing != Doing::Back;
        set(&made_up, State::Ended { doing, end: End::Done { notes: Vec::new() } });
    });
}

/// What the installer says of this computer.
#[derive(Debug, Clone, Deserialize)]
pub struct Look {
    #[serde(default)]
    pub secure_boot: bool,
    disks: Vec<Disk>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Disk {
    id: String,
    seen: String,
    name: String,
    size: u64,
    has: Vec<String>,
    parts: Vec<serde_json::Value>,
    /// There is something on it, and nobody knows what.
    other: bool,
    /// Why it can't be used, and why nothing can go beside what is on it.
    why: String,
    beside: String,
    free: u64,
    running: OldSystem,
}

/// The Linux that runs from it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct OldSystem {
    name: String,
    shrink: Option<Shrink>,
    /// What it would get back if Crumpet OS behind it went.
    back: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Shrink {
    why: String,
    least: u64,
    most: u64,
    encrypted: bool,
}

/// One way to install it here, of those the person chooses from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    disk: String,
    seen: String,
    /// The disk's name, and its size in bytes.
    pub name: String,
    pub size: u64,
    pub how: How,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    /// The system in use gets smaller, by between `least` and `most`, in GB.
    Smaller { system: String, least: u64, most: u64, suggested: u64, encrypted: bool },
    /// Into room that belongs to no partition, in GB.
    Room { free: u64 },
    /// A disk with nothing on it, all of it.
    Empty,
}

/// Crumpet OS, on a disk already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct There {
    disk: String,
    seen: String,
    /// What the system in use would get back without it, in GB. 0: it can't.
    pub back: u64,
}

impl Look {
    /// What can be chosen, the best first. Only what loses nobody anything: a disk that has
    /// something on it is never offered as a whole.
    pub fn ways(&self) -> Vec<Way> {
        if self.there().is_some() {
            return Vec::new();
        }
        let way = |disk: &Disk, how| Way {
            disk: disk.id.clone(),
            seen: disk.seen.clone(),
            name: disk.name.clone(),
            size: disk.size,
            how,
        };
        let mut ways: Vec<Way> = Vec::new();
        // (`used` is said of the disk that this system runs from: it can go beside that.)
        for disk in self.disks.iter().filter(|disk| matches!(disk.why.as_str(), "" | "used")) {
            if disk.why.is_empty() && disk.has.is_empty() && disk.parts.is_empty() && !disk.other {
                ways.push(way(disk, How::Empty));
                continue;
            }
            if disk.beside.is_empty() {
                ways.push(way(disk, How::Room { free: disk.free / GB }));
            }
            let shrink = disk.running.shrink.as_ref().filter(|shrink| shrink.why.is_empty());
            if let Some(shrink) = shrink.filter(|_| matches!(disk.beside.as_str(), "" | "room")) {
                // (Whole gigabytes that lie within what it said.)
                let (least, most) = (shrink.least.div_ceil(GB).max(1), shrink.most / GB);
                if least <= most {
                    let suggested = (most / 2).clamp(least, most);
                    let (system, encrypted) = (disk.running.name.clone(), shrink.encrypted);
                    ways.push(way(disk, How::Smaller { system, least, most, suggested, encrypted }));
                }
            }
        }
        ways.sort_by_key(|way| match way.how {
            How::Empty => 0,
            How::Room { .. } => 1,
            How::Smaller { .. } => 2,
        });
        ways
    }

    pub fn there(&self) -> Option<There> {
        let its =
            |disk: &&Disk| disk.running.back > 0 || disk.has.iter().any(|one| one == crumpet_fetch::crumpet_os::NAME);
        let disk = self.disks.iter().find(its)?;
        Some(There { disk: disk.id.clone(), seen: disk.seen.clone(), back: disk.running.back / GB })
    }

    /// Why there is no way, where there is none.
    pub fn why_none(&self) -> &'static str {
        let of = |disk: &Disk| Some((disk.beside.clone(), disk.running.shrink.as_ref()?.why.clone()));
        let of = self.disks.iter().find_map(of);
        match of.as_ref().map(|(beside, shrink)| (beside.as_str(), shrink.as_str())) {
            // (Left from an installation that broke off, RAID, or nothing it can tell apart.)
            Some((beside, _)) if !matches!(beside, "" | "room") => {
                "Crumpet OS can't tell where it may go on this system's disk."
            }
            Some((_, "room" | "")) => "This system needs too much of its disk itself to leave room for Crumpet OS.",
            Some((_, "several")) => {
                "This system's files are on several disks, so it can't be made smaller while it runs."
            }
            Some((_, "kind")) => "This system can't be made smaller while it runs: only one on Btrfs can.",
            _ => "None of this computer's disks has room for Crumpet OS.",
        }
    }
}

/// What the person asked for.
#[derive(Clone, PartialEq, Eq)]
pub enum Work {
    Install {
        way: Way,
        /// For [`How::Smaller`]: by how many GB.
        smaller: u64,
        /// The language Crumpet OS starts in, as the store calls its own.
        language: String,
        /// Asked for at every start. Empty: none.
        passphrase: String,
    },
    /// Start Crumpet OS at the next restart, once more.
    Next(There),
    /// Take it away, with everything in it, and give its room to the system in use.
    Back(There),
}

/// The languages its first setup has.
const LANGUAGES: [&str; 12] = ["ar", "de", "en", "es", "fr", "hi", "it", "ja", "ko", "pt", "ru", "zh"]; // (not shown)

/// Why this can't be the passphrase. It is typed before the computer knows its keyboard.
pub fn passphrase_wrong(passphrase: &str) -> Option<&'static str> {
    if !passphrase.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
        return Some("Use only letters, digits and signs of an English keyboard.");
    }
    match passphrase.len() {
        1..8 => Some("Use at least 8 characters."),
        257.. => Some("Use at most 256 characters."),
        _ => None,
    }
}

impl Work {
    pub fn doing(&self) -> Doing {
        match self {
            Work::Install { .. } => Doing::Install,
            Work::Next(_) => Doing::Next,
            Work::Back(_) => Doing::Back,
        }
    }

    fn request(&self) -> serde_json::Value {
        let (way, smaller, language, passphrase) = match self {
            Work::Install { way, smaller, language, passphrase } => (way, *smaller, language, passphrase),
            Work::Next(there) | Work::Back(there) => {
                return serde_json::json!({ "do": self.doing().word(), "disk": there.disk, "seen": there.seen });
            }
        };
        let how = if way.how == How::Empty { "whole" } else { "beside" }; // (not shown)
        let mut request =
            serde_json::json!({ "do": "put", "disk": way.disk, "seen": way.seen, "how": how, "first": "once" });
        if let How::Smaller { least, most, .. } = way.how {
            request["shrink"] = (smaller.clamp(least, most) * GB).into();
        }
        let language = language.split(['-', '_']).next().unwrap_or_default();
        if LANGUAGES.contains(&language) {
            request["language"] = language.into();
        }
        if !passphrase.is_empty() {
            request["passphrase"] = passphrase.as_str().into();
        }
        request
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    Install,
    Next,
    Back,
}

impl Doing {
    fn word(self) -> &'static str {
        match self {
            Doing::Install => "put",
            Doing::Next => "next",
            Doing::Back => "back",
        }
    }
}

/// Which part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// It has not said yet, or something this version does not know.
    Working,
    Shrinking,
    Writing,
    Checking,
    Starting,
}

impl At {
    pub fn label(self) -> &'static str {
        match self {
            At::Working => "Working…",
            At::Shrinking => "Making room…",
            At::Writing => "Copying Crumpet OS…",
            At::Checking => "Checking what was copied…",
            At::Starting => "Setting up the next start…",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Working { doing: Doing, at: At, percent: u8 },
    Ended { doing: Doing, end: End },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Done { notes: Vec<String> },
    Failed { why: String, detail: String },
}

/// What was written down, `held` being whether somebody is still at it.
fn read_state(text: &str, held: bool) -> Option<State> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Line {
        doing: String,
        at: Option<String>,
        percent: Option<u8>,
        done: bool,
        notes: Vec<String>,
        failed: Option<String>,
        detail: String,
        ended: Option<i32>,
    }
    let mut lines = text.lines().filter_map(|line| serde_json::from_str::<Line>(line).ok());
    let doing = match lines.next()?.doing.as_str() {
        "put" => Doing::Install,
        "next" => Doing::Next,
        "back" => Doing::Back,
        _ => return None,
    };
    let (mut at, mut percent, mut end, mut ended) = (At::Working, 0, None, false);
    for line in lines {
        if let Some(part) = line.at {
            percent = 0;
            at = match part.as_str() {
                "shrinking" => At::Shrinking,
                // (What is written to go without it again is no copy of it.)
                "writing" if doing == Doing::Install => At::Writing,
                "checking" => At::Checking,
                "starting" => At::Starting,
                _ => At::Working,
            };
        }
        percent = line.percent.map_or(percent, |percent| percent.min(100));
        if line.done {
            end = Some(End::Done { notes: line.notes });
        } else if let Some(why) = line.failed {
            end = Some(End::Failed { why, detail: line.detail });
        }
        ended |= line.ended.is_some();
    }
    // (It may have said how it ended and be putting its things away still.)
    if !ended && held {
        return Some(State::Working { doing, at, percent });
    }
    // Ended without a word: the program broke off, or was ended by force.
    Some(State::Ended { doing, end: end.unwrap_or(End::Failed { why: String::new(), detail: String::new() }) })
}

/// Is its file of no more use (see [`forget`])? Nothing of Crumpet OS is left then. (Where the
/// note says "again", the person is to ask for it once more after a restart.)
pub fn is_done_with(state: &State) -> bool {
    matches!(state, State::Ended { doing: Doing::Back, end: End::Done { notes } } if !notes.iter().any(|note| note == "again"))
}

const IN_ITS_MENU: &str = "This computer didn't take the new start entry. Choose Crumpet OS in its start menu, which a key such as F12 or Esc opens right after it is switched on.";

/// What is said at the end of it: a line, and what comes now.
pub fn says(doing: Doing, end: &End) -> (&'static str, &'static str) {
    let noted = |what: &str| matches!(end, End::Done { notes } if notes.iter().any(|note| note == what));
    match (end, doing) {
        (End::Done { .. }, Doing::Back) if noted("again") => (
            "Crumpet OS is gone.",
            "Restart, then press Remove Crumpet OS once more, and your files get the rest of the room.",
        ),
        (End::Done { .. }, Doing::Back) => ("Crumpet OS is gone.", "This system has its room back."),
        (End::Done { .. }, _) if noted("order") => ("Crumpet OS is on this computer.", IN_ITS_MENU),
        (End::Done { .. }, _) => (
            "Crumpet OS starts at the next restart.",
            "If something doesn't work there, turn the computer off and on, and this system is back.",
        ),
        (End::Failed { why, .. }, _) => match why.as_str() {
            "shrink" if doing == Doing::Install => (
                "This system couldn't be made smaller.",
                "Nothing of it is lost. Some of its room may belong to no partition now.",
            ),
            "order" => ("Crumpet OS can't be started from here.", IN_ITS_MENU),
            "changed" => {
                ("Something on the disk is different now.", "Nothing was written. Look again and choose once more.")
            }
            _ if doing == Doing::Back => ("Crumpet OS couldn't be removed.", "This system starts as before."),
            _ if doing == Doing::Next => ("Crumpet OS can't be started from here.", "This system starts as before."),
            _ => ("Crumpet OS wasn't installed.", "This system starts as before, and its files are there."),
        },
    }
}

#[cfg(test)]
mod tests;
