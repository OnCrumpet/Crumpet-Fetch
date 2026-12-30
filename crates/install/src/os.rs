//! The operating system itself: what it is, whether it has updates waiting, and
//! installing them.
//!
//! Everything goes through the system's own package manager, the way a person would do
//! it in a terminal. Checking never needs a password; installing asks for one through
//! the desktop's own prompt (`pkexec`). All access to the machine goes through [`Host`],
//! so the demo and the tests run the same code against a made-up machine and can never
//! change a real one.
//!
//! | System | Check | Install |
//! | --- | --- | --- |
//! | pacman | `checkupdates`, else the same done with `fakeroot`, else `pacman -Qu` | `pacman -Syuw`, room checked again, `pacman -Su` |
//! | apt | `apt-get -s --with-new-pkgs upgrade` | `apt-get update`, then `apt-get -y upgrade` |
//! | dnf | `dnf check-update` | `dnf -y upgrade --refresh` |
//! | zypper | `zypper -x list-updates` | `zypper update`; `dist-upgrade` on Tumbleweed |
//! | Crumpet OS | `crumpet-os-update check` | `crumpet-os-update install` |
//! | Flatpak | `flatpak remote-ls --updates` | `flatpak update -y` |
//! | firmware (fwupd) | `fwupdmgr get-updates --json` | `fwupdmgr update -y` |
//! | Windows, macOS | not checked | opens the system's own update page |
//!
//! One app can be updated by itself ([`update_one`]) where that leaves the system
//! sound: Flatpak, apt and dnf. pacman's packages are only updated all together.

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::model::human_size;
use crumpet_fetch::platform::{Os, Platform};
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::Mutex;

mod apt_sources;
mod crumpet_os;
pub use crumpet_os::{Change, Changes, HeldBack, SAYS};
mod image_steps;
pub use image_steps::{Heard, Step};

/// What a command printed and how it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    pub code: i32,
    pub stdout: String,
    /// What it said went wrong: read only to put a failure in words.
    pub stderr: String,
}

/// One thing a running updater said (see [`Host::stream_image`]).
pub enum Said<'a> {
    /// A line it printed.
    Line(&'a str),
    /// What `rpm-ostree` tells whoever listens.
    Heard(Heard),
}

/// What is told of an update while it goes (see [`update_telling`]).
pub enum Tell<'a> {
    /// A line for the log.
    Line(&'a str),
    /// Where a new image of the system is, about once a second while it downloads.
    Step(&'a Step),
}

/// The machine, as far as this module needs it.
pub trait Host: Send + Sync {
    /// Is this the computer the store is running on, and no made-up one? What has folders of
    /// Is this the computer the store is running on, and no made-up one? What has folders of
    /// its own to look in, as Homebrew has, is asked only there. (No answer of its own here:
    /// see `link`.)
    fn is_this_computer(&self) -> bool;
    fn read(&self, path: &str) -> Option<String>;
    fn exists(&self, path: &str) -> bool;
    /// When the file last changed, in seconds since 1970.
    fn modified(&self, path: &str) -> Option<u64>;
    fn env(&self, name: &str) -> Option<String>;
    /// Is this program installed?
    fn has(&self, program: &str) -> bool;
    /// Run a program to the end and collect what it printed.
    fn run(&self, program: &str, args: &[&str]) -> Result<Output>;
    /// The same, for a question that is not worth waiting long for: given up on
    /// after `seconds`.
    fn run_briefly(&self, program: &str, args: &[&str], seconds: u64) -> Result<Output> {
        let _ = seconds;
        self.run(program, args)
    }
    /// Run a program, passing on each line as it is printed. Returns its exit code.
    fn stream(&self, program: &str, args: &[&str], line: &mut dyn FnMut(&str)) -> Result<i32>;
    /// The same for `rpm-ostree` bringing in a new image of the system, with what it
    /// tells besides printing ([`Heard`]) passed on as it comes.
    fn stream_image(&self, program: &str, args: &[&str], said: &mut dyn FnMut(Said)) -> Result<i32> {
        self.stream(program, args, &mut |line| said(Said::Line(line)))
    }
    /// The names of what is in a folder. Empty where it cannot be read.
    fn list(&self, folder: &str) -> Vec<String> {
        let _ = folder;
        Vec::new()
    }
    /// How many bytes a file has; `None` where it is not there or cannot be read.
    fn size(&self, path: &str) -> Option<u64> {
        self.read(path).map(|text| text.len() as u64)
    }
    /// Where a link points, as it is written in the link. (This and the next have no
    /// answer of their own here: a machine that passes everything on to another, and
    /// left one out, would find no app open without a word.)
    fn link(&self, path: &str) -> Option<String>;
    /// Ask a running program to close, as the system does when it shuts down: it may
    /// put its things in order first, or not close at all. Never forced.
    fn ask_to_close(&self, pid: u32);
}

/// The computer the store is running on.
pub struct RealHost;

impl Host for RealHost {
    fn is_this_computer(&self) -> bool {
        true
    }
    fn read(&self, path: &str) -> Option<String> {
        std::fs::read(path).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    fn exists(&self, path: &str) -> bool {
        std::path::Path::new(path).exists()
    }

    fn size(&self, path: &str) -> Option<u64> {
        std::fs::metadata(path).ok().filter(|meta| meta.is_file()).map(|meta| meta.len())
    }

    fn link(&self, path: &str) -> Option<String> {
        std::fs::read_link(path).ok().map(|to| to.to_string_lossy().into_owned())
    }

    fn ask_to_close(&self, pid: u32) {
        #[cfg(unix)]
        // (0 and below stand for whole groups of programs: never those.)
        if let Some(pid) = libc::pid_t::try_from(pid).ok().filter(|pid| *pid > 1) {
            // SAFETY: a signal to one process, which the system checks is the person's own.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        #[cfg(not(unix))]
        let _ = pid;
    }

    fn modified(&self, path: &str) -> Option<u64> {
        let changed = std::fs::metadata(path).ok()?.modified().ok()?;
        Some(changed.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs())
    }

    fn env(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }

    fn has(&self, program: &str) -> bool {
        let Some(path) = std::env::var_os("PATH") else { return false };
        std::env::split_paths(&path).any(|dir| dir.join(program).is_file())
    }

    fn run(&self, program: &str, args: &[&str]) -> Result<Output> {
        run_within(program, args, RUN_LIMIT)
    }

    fn run_briefly(&self, program: &str, args: &[&str], seconds: u64) -> Result<Output> {
        run_within(program, args, std::time::Duration::from_secs(seconds))
    }

    /// What it prints goes to a file, which is read as it grows, and it runs in a
    /// group of its own. An updater changing the system must not be cut off because
    /// the store went away under it: with a pipe to the store, its next line after
    /// the store died would have ended it in the middle of its work, and a Ctrl-C
    /// meant for the store would have reached it too. [Seen to go on after its
    /// starter was killed with a stand-in script; not with a real package manager
    /// half way through an update.]
    fn stream(&self, program: &str, args: &[&str], line: &mut dyn FnMut(&str)) -> Result<i32> {
        stream_and(program, args, &mut |text| text.into_iter().for_each(&mut *line))
    }

    fn stream_image(&self, program: &str, args: &[&str], said: &mut dyn FnMut(Said)) -> Result<i32> {
        let listener = image_steps::listen();
        stream_and(program, args, &mut |text| {
            while let Some(heard) = listener.next() {
                said(Said::Heard(heard));
            }
            text.into_iter().for_each(|line| said(Said::Line(line)));
        })
    }

    fn list(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

/// `RealHost::stream`, which also calls `each` with no line whenever it has looked for
/// one: for what else is to be seen to while the program runs.
fn stream_and(program: &str, args: &[&str], each: &mut dyn FnMut(Option<&str>)) -> Result<i32> {
    use std::io::Read;
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| {
        sweep_run_files(&std::env::temp_dir(), &|pid| std::path::Path::new(&format!("/proc/{pid}")).exists());
    });
    let (path, said) = crate::install::run_file(".log")?; // (not shown)
    let mut command = Command::new(program);
    in_english(program, command.args(args));
    command.stdin(Stdio::null()).stdout(said.try_clone()?).stderr(said);
    crumpet_fetch::platform::no_window(&mut command);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            return Err(e.into());
        }
    };
    let mut reading = std::fs::File::open(&path)?;
    let mut held: Vec<u8> = Vec::new();
    let code = loop {
        // Asked before reading: once it has ended, this reading is the last of it.
        let ended = child.try_wait()?;
        each(None);
        let _ = reading.read_to_end(&mut held);
        while let Some(end) = held.iter().position(|byte| *byte == b'\n') {
            let text: Vec<u8> = held.drain(..=end).collect();
            each(Some(String::from_utf8_lossy(&text).trim_end_matches(['\n', '\r'])));
        }
        if let Some(status) = ended {
            if !held.is_empty() {
                each(Some(String::from_utf8_lossy(&held).trim_end_matches('\r')));
            }
            break status.code().unwrap_or(-1);
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    };
    let _ = std::fs::remove_file(&path);
    Ok(code)
}

/// Take away the files `RealHost::stream` left in `folder` (`crumpet-run-<pid>-<n>.log`)
/// when the store that ran them was ended before they were (killed mid-update): those
/// of a store no longer running, by its process number. (A tool still writing to one
/// goes on writing; the file is only taken out of the folder.) Linux only, where
/// `/proc` says what runs.
fn sweep_run_files(folder: &std::path::Path, running: &dyn Fn(u32) -> bool) {
    if !cfg!(target_os = "linux") {
        return;
    }
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let pid = name
            .strip_prefix("crumpet-run-") // (not shown)
            .filter(|_| name.ends_with(".log"))
            .and_then(|rest| rest.split('-').next())
            .and_then(|pid| pid.parse::<u32>().ok());
        if pid.is_some_and(|pid| pid != std::process::id() && !running(pid)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// How long a tool asked a question (is there an update, what is installed) has to
/// answer. Long enough for one that first refreshes its lists over the network; a tool
/// stuck behind another's lock, or on a network that never answers, is stopped, and
/// the check says so instead of never finishing.
const RUN_LIMIT: std::time::Duration = std::time::Duration::from_secs(180);

/// Have a tool answer in English, so that its output can be read. Flatpak in its own
/// way: with `LC_ALL` set it would take every language's translations for wanted, count
/// them as waiting, and fetch them for what is installed for one person.
fn in_english(program: &str, command: &mut Command) {
    match program {
        "flatpak" => crate::install::say_it_in_english(command),
        _ => drop(command.env("LC_ALL", "C")),
    }
}

/// Run a tool and read its answer, stopping it when it takes longer than `limit`.
fn run_within(program: &str, args: &[&str], limit: std::time::Duration) -> Result<Output> {
    use std::io::Read;
    // Tools are asked to answer in English so their output can be read.
    let mut command = Command::new(program);
    in_english(program, command.args(args));
    crumpet_fetch::platform::no_window(&mut command);
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Read as it comes, on a thread of its own, so a long answer cannot fill the pipe
    // and stall the tool while it is waited for. What it says went wrong the same
    // way: it is how a failure is put in words.
    let complaints = child.stderr.take();
    let complained = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut pipe) = complaints {
            let _ = pipe.read_to_end(&mut text);
        }
        text
    });
    let pipe = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut text);
        }
        text
    });
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Unsupported(format!("{program} did not answer in time, and was stopped.")));
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    };
    let stdout = reader.join().unwrap_or_default();
    let stderr = complained.join().unwrap_or_default();
    Ok(Output {
        code: status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

/// A made-up machine: files and command results given up front. Used by the demo and by
/// tests. After any command passed to [`Host::stream`] has run, the commands named in
/// `after_update` answer with their second result, as a machine would after updating.
#[derive(Default)]
pub struct FakeHost {
    pub files: HashMap<String, String>,
    pub modified: HashMap<String, u64>,
    pub env: HashMap<String, String>,
    pub programs: Vec<String>,
    /// Results by the whole command line, e.g. `"pacman -Qu"`.
    pub commands: HashMap<String, Output>,
    pub after_update: HashMap<String, Output>,
    /// What an install prints, and the code it ends with.
    pub install_lines: Vec<String>,
    pub install_code: i32,
    /// What one tool prints instead (`pacman`: the demo's transcript), by a word of
    /// its command line; the rest print `install_lines`.
    pub tool_lines: Vec<(String, Vec<String>)>,
    /// What `rpm-ostree` tells before it prints anything.
    pub heard: Vec<Heard>,
    /// Every command line that was streamed, in order.
    pub streamed: Mutex<Vec<String>>,
    /// Questions about a package file, and about the package it holds, are answered
    /// from the file's name, for any file: the demo's packages are made up, and their
    /// files are named only when they are downloaded. (A command given its own answer
    /// gets that.)
    pub package_files: bool,
    /// Of those, the packages whose scripts set up their maker's software source,
    /// and its host: (`larkspur`, `apt.larkspur.example`).
    pub package_sources: Vec<(String, String)>,
    /// Links, and where each points.
    pub links: Mutex<HashMap<String, String>>,
    /// The programs that were asked to close, in order: gone from `/proc` from then on.
    pub closed: Mutex<Vec<u32>>,
    /// Those that do not close when asked.
    pub stubborn: Vec<u32>,
}

impl FakeHost {
    pub fn file(mut self, path: &str, text: &str) -> Self {
        self.files.insert(path.to_string(), text.to_string());
        self
    }

    pub fn program(mut self, name: &str) -> Self {
        self.programs.push(name.to_string());
        self
    }

    pub fn command(mut self, line: &str, code: i32, stdout: &str) -> Self {
        self.commands.insert(line.to_string(), Output { code, stdout: stdout.to_string(), stderr: String::new() });
        self
    }

    /// A command that fails, and what it says went wrong.
    pub fn failing(mut self, line: &str, code: i32, stderr: &str) -> Self {
        self.commands.insert(line.to_string(), Output { code, stdout: String::new(), stderr: stderr.to_string() });
        self
    }

    /// What `line` answers once an update has been installed.
    pub fn then(mut self, line: &str, code: i32, stdout: &str) -> Self {
        self.after_update.insert(line.to_string(), Output { code, stdout: stdout.to_string(), stderr: String::new() });
        self
    }

    pub fn link_to(self, path: &str, to: &str) -> Self {
        self.links.lock().unwrap().insert(path.to_string(), to.to_string());
        self
    }

    /// A program that is running: its number, the one that started it, when it started
    /// (in hundredths of a second since the machine did), and its file.
    pub fn running(self, pid: u32, parent: u32, started: u64, exe: &str) -> Self {
        let name = exe.trim_end_matches(" (deleted)").rsplit('/').next().unwrap_or_default().to_string();
        let stat = format!("{pid} ({name}) S {parent} {}{started} 0", "0 ".repeat(17)); // (not shown)
        self.file(&format!("/proc/{pid}/stat"), &stat).link_to(&format!("/proc/{pid}/exe"), exe)
    }

    /// Is this a file of a made-up program that has been asked to close, and did?
    fn has_closed(&self, path: &str) -> bool {
        let pid = path.strip_prefix("/proc/").and_then(|rest| rest.split('/').next()?.parse::<u32>().ok());
        pid.is_some_and(|pid| !self.stubborn.contains(&pid) && self.closed.lock().unwrap().contains(&pid))
    }

    pub fn var(mut self, name: &str, value: &str) -> Self {
        self.env.insert(name.to_string(), value.to_string());
        self
    }
}

/// What a package manager says of a made-up package file and its package, from the
/// file's name: `lumen_0.19.2_amd64.deb` is the package `lumen`, version 0.19.2, for
/// any processor. (See `FakeHost::package_files`.)
fn package_answer(program: &str, args: &[&str]) -> Option<Output> {
    let said = |stdout: String| Some(Output { code: 0, stdout, stderr: String::new() });
    // A file's name, as the name of its package and its version.
    let of_file = |path: &str| -> (String, String) {
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path); // (`\` between folders on Windows.)
        let stem = file.trim_end_matches(".deb").trim_end_matches(".rpm");
        let stem = stem.split(".pkg.tar").next().unwrap_or(stem);
        // Only a `.deb` is named with underscores (`x86_64` has one of its own).
        let mut parts = stem.splitn(3, '_');
        if let (true, Some(name), Some(version)) = (file.ends_with(".deb"), parts.next(), parts.next()) {
            return (name.to_lowercase(), version.to_string());
        }
        // `name-1.2-1.noarch`, `name-1.2-1-x86_64`: the name ends where a number begins.
        let at = stem.match_indices('-').find(|(at, _)| stem[at + 1..].starts_with(|c: char| c.is_ascii_digit()));
        match at {
            Some((at, _)) => (stem[..at].to_lowercase(), "1.0-1".to_string()),
            None => (stem.to_lowercase(), "1.0-1".to_string()),
        }
    };
    let last = args.last().copied().unwrap_or_default();
    match (program, args.first().copied().unwrap_or_default()) {
        ("dpkg-deb", "-f") => {
            let (name, version) = of_file(args.get(1)?);
            let fields = format!("Package: {name}\nVersion: {version}\nArchitecture: all\n"); // (not shown)
            said(fields)
        }
        ("dpkg-deb", "-c") => said(String::new()), // (not shown)
        // Installing the file brings it alone; taking it off takes it alone.
        ("apt-get", "-s") if args.get(1) == Some(&"install") => {
            said(format!("Inst {} (1.0 local-deb [all])\n", of_file(last).0)) // (not shown)
        }
        ("apt-get", "-s") => said(String::new()),
        ("dpkg-query", "-W") => said("install ok installed 1.0".to_string()), // (not shown)
        ("rpm", "-qp") if args.get(1) == Some(&"--queryformat") => said(format!("{} 1.0-1 noarch", of_file(last).0)), // (not shown)
        ("rpm", "-qp" | "-qpl") => said(String::new()), // (not shown)
        ("rpm", "--checksig") => said(format!("{last}: digests signatures OK\n")), // (not shown)
        ("rpm", "-q") => said("1.0-1".to_string()),     // (not shown)
        ("pacman", "-Qp") => said(format!("{} 1.0-1\n", of_file(last).0)), // (not shown)
        ("pacman", "-Q") => said(format!("{last} 1.0-1\n")), // (not shown)
        _ => None,
    }
}

fn command_line(program: &str, args: &[&str]) -> String {
    std::iter::once(program).chain(args.iter().copied()).collect::<Vec<_>>().join(" ")
}

impl Host for FakeHost {
    fn is_this_computer(&self) -> bool {
        false
    }
    fn read(&self, path: &str) -> Option<String> {
        self.files.get(path).filter(|_| !self.has_closed(path)).cloned()
    }

    fn link(&self, path: &str) -> Option<String> {
        self.links.lock().unwrap().get(path).filter(|_| !self.has_closed(path)).cloned()
    }

    fn ask_to_close(&self, pid: u32) {
        self.closed.lock().unwrap().push(pid);
    }

    fn exists(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    fn modified(&self, path: &str) -> Option<u64> {
        self.modified.get(path).copied()
    }

    fn env(&self, name: &str) -> Option<String> {
        self.env.get(name).cloned()
    }

    fn has(&self, program: &str) -> bool {
        self.programs.iter().any(|p| p == program)
    }

    fn run(&self, program: &str, args: &[&str]) -> Result<Output> {
        let line = command_line(program, args);
        // What a tool answers after an update is what it answers once *its* update has
        // run: updating the packages leaves the firmware waiting, and the other way.
        // (`checkupdates` asks for pacman.)
        let tool = if program == "checkupdates" { "pacman" } else { program }; // (not shown)
        if self.streamed.lock().unwrap().iter().any(|ran| ran.split_whitespace().any(|word| word == tool)) {
            if let Some(out) = self.after_update.get(&line) {
                return Ok(out.clone());
            }
        }
        if let Some(said) = self.commands.get(&line) {
            return Ok(said.clone());
        }
        // A package that sets up its maker's source says so in its script, as
        // Chrome's does.
        if self.package_files
            && program == "dpkg-deb"
            && args.first() == Some(&"-I")
            && args.get(2) == Some(&"postinst")
        {
            let file = args.get(1).copied().unwrap_or_default().rsplit(['/', '\\']).next().unwrap_or_default();
            if let Some((_, host)) = self.package_sources.iter().find(|(name, _)| file.starts_with(&format!("{name}_")))
            {
                let script = format!("echo 'deb https://{host}/ stable main' > /etc/apt/sources.list.d/{host}.list\n"); // (not shown)
                return Ok(Output { code: 0, stdout: script, stderr: String::new() });
            }
        }
        match self.package_files.then(|| package_answer(program, args)).flatten() {
            Some(said) => Ok(said),
            None => Err(Error::NotFound(format!("{line}: no such command here"))),
        }
    }

    fn stream(&self, program: &str, args: &[&str], line: &mut dyn FnMut(&str)) -> Result<i32> {
        let ran = command_line(program, args);
        self.streamed.lock().unwrap().push(ran.clone());
        let own = self.tool_lines.iter().find(|(tool, _)| ran.split_whitespace().any(|word| word == tool));
        for text in own.map_or(&self.install_lines, |(_, lines)| lines) {
            line(text);
        }
        Ok(self.install_code)
    }

    fn stream_image(&self, program: &str, args: &[&str], said: &mut dyn FnMut(Said)) -> Result<i32> {
        self.heard.iter().cloned().for_each(|heard| said(Said::Heard(heard)));
        self.stream(program, args, &mut |line| said(Said::Line(line)))
    }

    /// What the made-up files say is in the folder.
    fn list(&self, folder: &str) -> Vec<String> {
        let inside = format!("{}/", folder.trim_end_matches('/'));
        let mut names: Vec<String> = self
            .files
            .keys()
            .filter_map(|path| path.strip_prefix(&inside))
            .map(|rest| rest.split('/').next().unwrap_or(rest).to_string())
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

// ---- what the system is ----------------------------------------------------------

/// One line of the information table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub name: &'static str,
    pub value: String,
}

/// The system's own page for updates, where the store cannot install them itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    pub label: &'static str,
    /// Handed to the system to open.
    pub target: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// "Ubuntu 24.04.1 LTS"
    pub name: String,
    /// The line under the name: "Linux 6.8.0 · x86_64".
    pub tagline: String,
    pub facts: Vec<Fact>,
    /// The package managers whose updates the store checks and installs here.
    pub managers: Vec<Manager>,
    pub handoff: Option<Handoff>,
    /// Why updates cannot be handled here, when they cannot.
    pub note: String,
    /// A rolling openSUSE (Tumbleweed, Slowroll), which is moved on as a whole.
    pub rolling: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Manager {
    Pacman,
    Apt,
    Dnf,
    /// openSUSE's.
    Zypper,
    /// Alpine's and postmarketOS's.
    Apk,
    /// A system that is one whole image (Fedora Atomic and those built on it).
    RpmOstree,
    /// Crumpet OS, which is one whole image too, through its own command (see
    /// `os/crumpet_os.rs`).
    CrumpetOs,
    Flatpak,
    /// The firmware of the device and of what is plugged into it, through fwupd.
    Firmware,
}

impl Manager {
    /// Does updating through it show the system's password prompt? Then it waits for
    /// the person: nothing that asks is started while nobody is there.
    pub fn asks_for_password(self) -> bool {
        // (fwupd asks through the desktop's prompt itself, and firmware is never
        // changed while nobody is there: it may restart the device.)
        matches!(
            self,
            Manager::Pacman | Manager::Apt | Manager::Dnf | Manager::Zypper | Manager::Apk | Manager::Firmware
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Manager::Pacman => "pacman",
            Manager::Apt => "apt",
            Manager::Dnf => "dnf",
            Manager::Zypper => "zypper",
            Manager::Apk => "apk",
            Manager::RpmOstree => "rpm-ostree",
            Manager::CrumpetOs => "Crumpet OS", // (not shown)
            Manager::Flatpak => "Flatpak",
            Manager::Firmware => "fwupd",
        }
    }
}

/// The packages the person told Linux Mint's Update Manager to ignore
/// (`com.linuxmint.updates blacklisted-packages`, per person, read with gsettings):
/// "name", or "name=version" for that version alone. Empty off Mint.
/// [The setting as mintupdate writes it; read only from stand-ins.]
fn mint_ignored(host: &dyn Host) -> Vec<String> {
    if !host.has("mintupdate") && !host.has("mintupdate-cli") {
        return Vec::new();
    }
    let Ok(out) = host.run_briefly("gsettings", &["get", "com.linuxmint.updates", "blacklisted-packages"], 10) else {
        return Vec::new();
    };
    // "['mint-y-icons', 'firefox=134.0+linuxmint1']", or "@as []".
    out.stdout.split('\'').skip(1).step_by(2).map(|entry| entry.trim().to_string()).filter(|e| !e.is_empty()).collect()
}

/// Does Mint's ignore list hold this package, or this version of it?
fn ignores(ignored: &[String], name: &str, version: &str) -> bool {
    ignored.iter().any(|entry| match entry.split_once('=') {
        Some((package, only)) => package == name && only == version,
        None => entry == name,
    })
}

/// What `apk version -l '<'` lists: each installed package older than what the lists
/// offer, as `<name>-<version>  <  <newer>`, under a heading line.
fn parse_apk_version(text: &str) -> Vec<Pending> {
    text.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            let [installed, "<", newer] = words.as_slice() else { return None };
            // apk's versions end "-r<n>": the name is what comes before the last two parts.
            let mut parts = installed.rsplitn(3, '-');
            let (release, version, name) = (parts.next()?, parts.next()?, parts.next()?);
            release.starts_with('r').then(|| Pending {
                name: name.to_string(),
                from: format!("{version}-{release}"),
                to: newer.to_string(),
                manager: Manager::Apk,
                release: None,
            })
        })
        .collect()
}

/// A value from an `os-release` file, without its quotes.
fn os_release_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let value = line.strip_prefix(key)?.strip_prefix('=')?;
        let value = value.trim().trim_matches('"').trim_matches('\'');
        (!value.is_empty()).then(|| value.to_string())
    })
}

fn first_line(text: Option<String>) -> Option<String> {
    text.and_then(|t| t.lines().next().map(|l| l.trim().to_string())).filter(|l| !l.is_empty())
}

/// "8 × Example Processor 5600" from `/proc/cpuinfo`.
fn processor(cpuinfo: &str) -> Option<String> {
    let value = |line: &str| line.split_once(':').map(|(_, v)| v.split_whitespace().collect::<Vec<_>>().join(" "));
    let threads = cpuinfo.lines().filter(|l| l.starts_with("processor")).count();
    let model = cpuinfo
        .lines()
        .find(|l| l.starts_with("model name") || l.starts_with("Model") || l.starts_with("Hardware")) // (not shown)
        .and_then(value)?;
    Some(if threads > 1 { format!("{threads} × {model}") } else { model })
}

/// "16 GB" from `/proc/meminfo`, rounded as it is sold.
fn memory(meminfo: &str) -> Option<String> {
    let kb: u64 = meminfo.lines().find_map(|l| l.strip_prefix("MemTotal:"))?.split_whitespace().next()?.parse().ok()?;
    let gb = kb as f64 / 1_048_576.0;
    Some(if gb >= 1.0 { format!("{} GB", gb.ceil() as u64) } else { format!("{} MB", kb / 1024) })
}

/// "212.4 GB free of 465.6 GB" from `df -Pk <folder>`.
/// The room on the home folder's disk, in words ("213 GB free of 466 GB"). Of where
/// the person's things go: on a system that is one image the root is a small
/// read-only one ("765 MB free of 766 MB"), and everything else is on /var, which
/// holds the home folders.
pub fn storage_now(host: &dyn Host) -> Option<String> {
    let home = host.env("HOME").filter(|home| home.starts_with('/')).unwrap_or_else(|| "/".to_string());
    host.run("df", &["-Pk", &home]).ok().and_then(|out| storage(&out.stdout))
}

fn storage(df: &str) -> Option<String> {
    let fields: Vec<&str> = df.lines().nth(1)?.split_whitespace().collect();
    let (total, free): (u64, u64) = (fields.get(1)?.parse().ok()?, fields.get(3)?.parse().ok()?);
    Some(format!("{} free of {}", human_size(free * 1024), human_size(total * 1024)))
}

fn desktop(host: &dyn Host) -> Option<String> {
    let name = host.env("XDG_CURRENT_DESKTOP")?.replace(':', ", ");
    Some(match host.env("XDG_SESSION_TYPE").as_deref() {
        Some("wayland") => format!("{name} (Wayland)"),
        Some("x11") => format!("{name} (X11)"),
        _ => name,
    })
}

/// Describe the system. Nothing here touches the network.
pub fn describe(host: &dyn Host, platform: &Platform) -> Report {
    let mut report = Report { name: platform.os_name.clone(), ..Report::default() };
    let mut fact = |name: &'static str, value: Option<String>| {
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
            report.facts.push(Fact { name, value });
        }
    };
    let arch = platform.arch.label().to_string();
    let mut kernel = None;
    match platform.os {
        Os::Linux => {
            let release = host.read("/etc/os-release").or_else(|| host.read("/usr/lib/os-release")).unwrap_or_default();
            let pretty = os_release_value(&release, "PRETTY_NAME");
            // A rolling distribution has no version: it is always the newest there is.
            let rolling = os_release_value(&release, "BUILD_ID").as_deref() == Some("rolling");
            let version = os_release_value(&release, "VERSION")
                .or_else(|| os_release_value(&release, "VERSION_ID"))
                .or_else(|| rolling.then(|| "Rolling release: always the newest".to_string()));
            // Built on a Fedora Atomic desktop, a system names that base in its version
            // ("45.20261203 (Kinoite)" on Bazzite): the version is its own, the name not.
            let fedora = os_release_value(&release, "ID").as_deref() == Some("fedora");
            let version = version.map(|version| {
                const BASES: [&str; 5] = [" (Kinoite)", " (Silverblue)", " (Sericea)", " (Onyx)", " (Cosmic Atomic)"]; // (not shown)
                match BASES.iter().find(|base| version.ends_with(**base)).filter(|_| !fedora) {
                    Some(base) => version.trim_end_matches(*base).to_string(),
                    None => version,
                }
            });
            kernel = first_line(host.read("/proc/sys/kernel/osrelease"));
            fact("Operating system", pretty.clone().or_else(|| Some(platform.os_name.clone())));
            fact("Version", version);
            fact("Supported until", os_release_value(&release, "SUPPORT_END"));
            fact("Linux kernel", kernel.clone());
            fact("Processor type", Some(arch.clone()));
            fact("Desktop environment", desktop(host));
            fact("Processor", host.read("/proc/cpuinfo").as_deref().and_then(processor));
            fact("Memory", host.read("/proc/meminfo").as_deref().and_then(memory));
            // Of where the person's things go: the home folder's disk. On a system that
            // is one image the root is a small read-only one ("765 MB free of 766 MB"),
            // and everything else is on /var, which holds the home folders.
            fact("Storage", storage_now(host));
            fact("Device name", first_line(host.read("/proc/sys/kernel/hostname")));
            if let Some(pretty) = pretty {
                report.name = pretty;
            }
        }
        Os::Windows => {
            // "Microsoft Windows [Version 10.0.22631.4460]"
            let version = host.run("cmd", &["/C", "ver"]).ok().and_then(|out| {
                let text = out.stdout.trim().to_string();
                text.split_once("[Version ").map(|(_, v)| v.trim_end_matches(']').to_string())
            });
            let (name, release) = windows_name(host, version.as_deref());
            fact("Operating system", Some(name.clone().unwrap_or_else(|| platform.os_name.clone())));
            fact(
                "Version",
                match (release, &version) {
                    (Some(release), Some(build)) => Some(format!("{release} ({build})")),
                    (release, build) => release.or(build.clone()),
                },
            );
            fact("Processor type", Some(arch.clone()));
            fact("Processor", host.env("PROCESSOR_IDENTIFIER"));
            fact("Device name", host.env("COMPUTERNAME"));
            if let Some(name) = name {
                report.name = name;
            }
        }
        Os::MacOs => {
            let ask = |program: &str, args: &[&str]| first_line(host.run(program, args).ok().map(|out| out.stdout));
            let version = ask("sw_vers", &["-productVersion"]);
            if let Some(version) = &version {
                report.name = format!("macOS {version}");
            }
            let bytes = ask("sysctl", &["-n", "hw.memsize"]).and_then(|t| t.parse::<u64>().ok());
            fact("Operating system", Some("macOS".to_string()));
            fact("Version", version);
            fact("Build", ask("sw_vers", &["-buildVersion"]));
            fact("Processor type", Some(arch.clone()));
            fact("Processor", ask("sysctl", &["-n", "machdep.cpu.brand_string"]));
            fact("Memory", bytes.map(|b| format!("{} GB", b / 1_073_741_824)));
        }
        Os::Android | Os::Ios => {
            fact("Operating system", Some(platform.os_name.clone()));
            fact("Processor type", Some(arch.clone()));
        }
    }
    report.tagline = match kernel {
        Some(kernel) => format!("Linux {kernel}  ·  {arch}"),
        None => arch,
    };

    match platform.os {
        Os::Linux => {
            let linux = platform.linux.as_ref();
            // An image-based system (Fedora Atomic, SteamOS, Ubuntu Touch) replaces itself as a whole;
            // its package manager must not be used to update it.
            let own = linux.is_some_and(|l| l.family == crumpet_fetch::platform::LinuxFamily::CrumpetOs);
            let touch = linux.is_some_and(|l| l.ubuntu_touch);
            let image = own || host.exists("/run/ostree-booted") || host.has("steamos-update") || touch;
            if !image {
                if linux.is_some_and(|l| l.pacman) && host.has("pacman") {
                    report.managers.push(Manager::Pacman);
                }
                if linux.is_some_and(|l| l.dpkg) && host.has("apt-get") {
                    report.managers.push(Manager::Apt);
                }
                if linux.is_some_and(|l| l.rpm) && host.has("dnf") {
                    report.managers.push(Manager::Dnf);
                }
                if linux.is_some_and(|l| l.family == crumpet_fetch::platform::LinuxFamily::Alpine) && host.has("apk") {
                    report.managers.push(Manager::Apk);
                }
                // openSUSE (which may have dnf beside it, but is looked after with zypper).
                // Only where the system says it is one: zypper can be installed on
                // Fedora too, with nothing behind it.
                let about =
                    host.read("/etc/os-release").or_else(|| host.read("/usr/lib/os-release")).unwrap_or_default();
                let id = os_release_value(&about, "ID").unwrap_or_default();
                let like = os_release_value(&about, "ID_LIKE").unwrap_or_default();
                let suse = id.contains("suse") || like.contains("suse"); // (not shown)
                if suse && linux.is_some_and(|l| l.rpm) && host.has("zypper") && !host.has("transactional-update") {
                    report.managers.retain(|manager| *manager != Manager::Dnf);
                    report.managers.push(Manager::Zypper);
                    // Tumbleweed and Slowroll move as a whole: see `update_commands`.
                    report.rolling = id.contains("tumbleweed") || id.contains("slowroll");
                    // (not shown)
                }
            }
            // One that is built with rpm-ostree is updated with it: the new image is
            // fetched beside the running one and takes over at the next start.
            let ostree = image && host.exists("/run/ostree-booted") && host.has("rpm-ostree");
            if ostree {
                report.managers.push(Manager::RpmOstree);
            }
            // (An image without the command is looked after by whoever built it.)
            let own = own && host.has(crumpet_os::COMMAND);
            if own {
                report.managers.push(Manager::CrumpetOs);
            }
            if host.has("flatpak") {
                report.managers.push(Manager::Flatpak);
            }
            // Firmware, on any kind of system that has fwupd.
            if host.has("fwupdmgr") {
                report.managers.push(Manager::Firmware);
            }
            if ostree || own {
                report.note =
                    "This system updates as one whole image. Crumpet Market fetches the new one, and it takes over \
                               the next time this device starts."
                        .to_string();
            } else if touch {
                report.note =
                    "Ubuntu Touch updates as one whole image, from its System Settings, and so do the apps from OpenStore."
                        .to_string();
            } else if image {
                report.note = "This system updates as one whole image. Use its own updater for the system itself; \
                               apps from Flathub are updated here."
                    .to_string();
            } else if report.managers.iter().all(|m| matches!(m, Manager::Flatpak | Manager::Firmware)) {
                report.note = "Crumpet Market does not know how to update this kind of Linux yet. Use its own updater."
                    .to_string();
            }
        }
        Os::Windows => {
            report.handoff = Some(Handoff { label: "Open Windows Update", target: "ms-settings:windowsupdate" });
            report.note = match report.name.starts_with("Windows 10") {
                // (Its support ended on 14 October 2025.)
                true => "Windows 10 no longer gets security updates from Microsoft. Windows Update shows what is still offered.",
                false => "Windows updates itself. Windows Update shows what is waiting.",
            }
            .to_string();
        }
        Os::MacOs => {
            report.handoff = Some(Handoff {
                label: "Open Software Update",
                target: "x-apple.systempreferences:com.apple.preferences.softwareupdate",
            });
            report.note = "macOS updates itself. Software Update shows what is waiting.".to_string();
        }
        Os::Android | Os::Ios => {
            report.note = "System updates are in this device's own Settings.".to_string();
        }
    }
    let names: Vec<&str> = report.managers.iter().map(|m| m.label()).collect();
    if !names.is_empty() {
        report.facts.push(Fact { name: "Updates through", value: names.join(", ") });
    }
    report
}

// ---- updates -----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub name: String,
    /// Installed version; empty when the tool does not say.
    pub from: String,
    pub to: String,
    pub manager: Manager,
    /// Set when this is a whole new release of the system rather than an update to the
    /// one in use: where the system moves to in order to get it.
    pub release: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Check {
    pub pending: Vec<Pending>,
    /// Something already installed only takes effect after a restart.
    pub restart_needed: bool,
    /// Managers that could not be asked, in words.
    pub problems: Vec<String>,
    /// When the list of available packages was last fetched, where checking relies on
    /// it (apt, zypper, apk, and pacman without `checkupdates`).
    pub lists_fetched: Option<u64>,
    /// A whole new release of the system is out, by its own word, where Crumpet Market does not
    /// move to it itself: its name ("24.04.5 LTS").
    pub newer_release: Option<String>,
    /// An update of the system is being installed right now, by whoever started it:
    /// one begun before Crumpet Market was closed and opened again, say.
    pub installing: bool,
    /// A whole-image system was restarted and the image that was waiting did not take
    /// over: why, where the system's own record says (it may be empty). Asking for
    /// another restart would only go round again.
    pub restart_failed: Option<String>,
    /// What the person made of the system, on one that can be changed (Crumpet OS).
    pub changes: Option<Changes>,
    /// An update was cut off and left the system's packages needing to be put right
    /// before anything else can be installed.
    pub repair: Option<Repair>,
    /// Settings files an update could not replace because the person had changed
    /// them, and left the new one beside (Arch's `.pacnew`): until merged, the old
    /// settings stay in use.
    pub pacnew: Vec<String>,
    /// Updates apt keeps back and does not install: held on purpose (`apt-mark
    /// hold`), or Ubuntu bringing an update to everyone in stages. And what pacman's
    /// settings hold back (`IgnorePkg`, `IgnoreGroup`), with the rest of its kernel's
    /// group where it is in one.
    pub held: Vec<String>,
    /// On a whole-image system: the image before this one, kept to go back to, by
    /// its version ("45.20261201.0"). None where there is none, or one is waiting.
    pub rollback: Option<String>,
    /// On Arch: the way back if the computer does not start after an update: the
    /// second kernel to choose in the boot menu, and whether snapshots are there too
    /// (see [`way_back`]). None with one kernel.
    pub way_back: Option<(String, bool)>,
    /// On a whole-image system: the image waiting for the restart is older than the
    /// running one (going back, not an update; see `staged_is_older`).
    pub goes_back: bool,
    /// On Arch: the kernel this computer was started from, where another kernel's
    /// files are missing and this one is not among them: it was chosen in the boot
    /// menu after the usual one failed, and the boot loader may go on starting it
    /// (Limine remembers the last). See [`started_from_fallback`].
    pub started_from: Option<String>,
    /// The room on the home folder's disk as of this check ("2.7 GB free of 40 GB"),
    /// the same as the report's "Storage" when it was made: the page went on showing
    /// the figure from the start while an update filled the disk (A17).
    pub storage: Option<String>,
}

/// What an update that was cut off (the power went, the device was switched off) can
/// leave behind, where one command puts it right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repair {
    /// dpkg stopped part way through setting packages up.
    Dpkg,
    /// pacman's lock is still there, and no pacman is running to hold it.
    PacmanLock,
    /// The rpm database cannot be read.
    Rpmdb,
    /// An Arch kernel's files are missing from where the computer starts it (see
    /// `arch_kernels_missing`): mkinitcpio takes them away early in an update that
    /// includes a kernel and writes them back only at its end.
    ArchKernels,
    /// pacman began changing the system and did not finish (its log says so).
    PacmanUnfinished,
    /// dnf was cut off and left the old and the new of packages both recorded as
    /// installed (`dnf check --duplicates`): 455 of them after one power cut.
    DnfDuplicates,
}

impl Repair {
    /// What is wrong and what Repair does about it, for the system's page.
    pub fn why(self) -> &'static str {
        match self {
            Repair::Dpkg => "An earlier update was cut off before it finished. Repair lets it finish.",
            Repair::PacmanLock => "An earlier update was cut off and left pacman locked. Repair removes the lock.",
            Repair::Rpmdb => "The system's list of installed packages is damaged. Repair rebuilds it.",
            Repair::ArchKernels => {
                "Your computer may not start: the system's kernel files are missing. Repair puts them back."
            }
            Repair::PacmanUnfinished => "An earlier update stopped partway. Repair finishes it.",
            Repair::DnfDuplicates => {
                "An earlier update was cut off and left packages recorded twice. Repair removes the old copies."
            }
        }
    }

    /// The command that puts it right, through the desktop's password prompt.
    /// [None has been run on a system in that state. `rm` of a stale lock was run
    /// for real on Arch, by hand, as the same command.]
    pub fn command(self) -> (&'static str, Vec<&'static str>) {
        match self {
            Repair::Dpkg => ("pkexec", vec!["sh", "-c", DPKG_REPAIR]),
            // (Each Arch repair does all of it: the lock, the update finished, what
            // lost its files installed again, the kernels and their start-up images.)
            Repair::PacmanLock | Repair::ArchKernels | Repair::PacmanUnfinished => {
                ("pkexec", vec!["sh", "-c", PACMAN_REPAIR])
            }
            Repair::Rpmdb => ("pkexec", vec!["rpm", "--rebuilddb"]),
            // (dnf keeps the newer of each and takes the older's record away.)
            Repair::DnfDuplicates => ("pkexec", vec!["dnf", "remove", "--duplicates", "-y"]),
        }
    }
}

const PACMAN_LOCK: &str = "/var/lib/pacman/db.lck"; // (not shown)

/// Exit code of `DPKG_REPAIR` when three rounds left dpkg or apt still unsound.
const DPKG_NOT_SOUND: i32 = 3;

/// Debian's repair after a cut-off update, run as root, with one password. Every step
/// runs even where the one before failed, in rounds until dpkg's audit and apt's own
/// check are both clean (at most three):
/// what dpkg can finish (`dpkg --configure -a`); what is missing fetched and set up
/// (`apt-get -f install`, given no names: apt refuses names while anything is broken,
/// "Try 'apt --fix-broken install' with no packages"); what dpkg says must be installed
/// again (reinstall required, or half-installed: `--configure` cannot finish those),
/// read before the round and again after `-f install`, plus any the caller names
/// after the text (`$@`, never spliced in), installed again together, else one by
/// one; then set up again. A power cut while a kernel's modules are unpacked leaves
/// both kinds at once: the modules half there, and packages waiting for the kernel.
/// [Run against stand-in dpkg, dpkg-query and apt-get that answer as the real ones did
/// on Ubuntu 26.04, Mint 22.3 and Debian 13 after such cuts; not yet on a real cut.]
const DPKG_REPAIR: &str = "set -f; export DEBIAN_FRONTEND=noninteractive; \
    aptget() { apt-get -y -o DPkg::Lock::Timeout=120 -o Dpkg::Options::=--force-confold \"$@\"; }; \
    left() { dpkg-query -W -f='${binary:Package} ${db:Status-Eflag} ${db:Status-Status}\\n' \"$@\" 2>/dev/null \
        | awk '$2 == \"reinstreq\" || $3 == \"half-installed\" { print $1 }' | sort -u; }; \
    sound() { [ -z \"$(dpkg --audit 2>&1)\" ] && apt-get check >/dev/null 2>&1; }; \
    named=\"$*\"; round=1; \
    while :; do \
        before=$(left; [ -n \"$named\" ] && left $named); \
        dpkg --configure -a; \
        aptget -f install; \
        again=$( { left; [ -n \"$before\" ] && left $before; } | sort -u); \
        if [ -n \"$again\" ]; then \
            aptget install --reinstall -- $again || for one in $again; do aptget install --reinstall -- \"$one\"; done; \
        fi; \
        dpkg --configure -a; \
        sound && exit 0; \
        [ $round -ge 3 ] && exit 3; \
        round=$((round + 1)); \
    done"; // (not shown)

/// The Arch kernel packages whose kernel or start-up image is not where the boot
/// loader takes it from. Each kernel names its package beside its modules
/// (`/usr/lib/modules/<release>/pkgbase`); it is whole where any of the layouts in
/// use has it (see `arch_root_sh!`'s `whole`): mkinitcpio's preset paths, else GRUB's
/// `/boot/vmlinuz-<name>` with `initramfs-<name>.img`; limine-mkinitcpio-hook's
/// `/boot/<machine-id>/<name>/`; kernel-install's `<ESP>/<token>/<release>/`; a unified
/// image in `EFI/Linux`. Where `/boot` cannot be read (CachyOS mounts its ESP there for
/// root alone) only what can be seen outside it is said (see `unfinished_kernels`):
/// the rest is "cannot check here", never "missing", and the update and Repair check
/// it as root themselves.
pub fn arch_kernels_missing(host: &dyn Host) -> Vec<String> {
    let mut missing = unfinished_kernels(host);
    // (Readable, a /boot has something in it: an ESP has its EFI folder.)
    if host.list("/boot").is_empty() {
        missing.sort();
        missing.dedup();
        return missing;
    }
    let kernels = arch_kernels(host);
    for (name, release) in &kernels {
        let others: Vec<&str> = kernels.iter().map(|(other, _)| other.as_str()).filter(|other| other != name).collect();
        if !arch_kernel_whole(host, name, release, &others) && !arch_kernel_out_of_sight(host, name) {
            missing.push(name.clone());
        }
    }
    // A kernel package whose modules no longer name it (a cut or a full disk took
    // its `pkgbase` away, with the rest of its files): its record is all that is left.
    missing.extend(lost_kernels(host));
    missing.sort();
    missing.dedup();
    missing
}

/// Each installed kernel's package and release, from the folders of its modules. Where a
/// package has several and its record names one of them, only that one: an old folder
/// that `kernel-modules-hook` put back until the restart has nothing in `/boot`.
fn arch_kernels(host: &dyn Host) -> Vec<(String, String)> {
    let plain = |name: &str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    let all: Vec<(String, String)> = host
        .list("/usr/lib/modules")
        .into_iter()
        .filter_map(|release| {
            let name = host.read(&format!("/usr/lib/modules/{release}/pkgbase"))?;
            let name = name.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_string();
            plain(&name).then_some((name, release))
        })
        .collect();
    let recorded = |name: &str, release: &str| {
        let line = format!("usr/lib/modules/{release}/pkgbase");
        host.list("/var/lib/pacman/local")
            .iter()
            .filter(|folder| folder.rsplitn(3, '-').nth(2) == Some(name))
            .filter_map(|folder| host.read(&format!("/var/lib/pacman/local/{folder}/files")))
            .any(|files| files.lines().any(|file| file == line))
    };
    all.iter()
        .filter(|(name, release)| {
            let twins: Vec<&String> = all.iter().filter(|(n, r)| n == name && r != release).map(|(_, r)| r).collect();
            twins.is_empty() || recorded(name, release) || !twins.iter().any(|twin| recorded(name, twin))
        })
        .cloned()
        .collect()
}

/// The EFI disks that are mounted and show this person nothing: closed to all but root,
/// as EndeavourOS's installer mounts `/efi`, or just empty. (An EFI disk in use always
/// has its `EFI` folder.)
fn closed_esps(host: &dyn Host) -> Vec<&'static str> {
    let mounts = host.read("/proc/mounts").unwrap_or_default();
    ["/efi", "/boot/efi"]
        .into_iter()
        .filter(|esp| mounts.lines().any(|line| line.split_whitespace().nth(1) == Some(*esp)))
        .filter(|esp| host.list(esp).is_empty())
        .collect()
}

/// Could this kernel, not found where it can be looked for, be on an EFI disk the
/// person may not read? Then it is "cannot check here", not "missing", as with a closed
/// `/boot`; root's scripts look themselves. Not where the kernel's place is known to be
/// open: its preset names files elsewhere, or `/boot` has GRUB's menu or one of the
/// kernel's two files, as beside an EFI disk that only holds the boot loader.
fn arch_kernel_out_of_sight(host: &dyn Host, name: &str) -> bool {
    let closed = closed_esps(host);
    if closed.is_empty() {
        return false;
    }
    let inside = |path: &String| closed.iter().any(|esp| path.starts_with(&format!("{esp}/")));
    let preset = host.read(&format!("/etc/mkinitcpio.d/{name}.preset")).unwrap_or_default();
    let named: Vec<String> =
        ["default_uki", "ALL_kver", "default_image"].iter().filter_map(|key| preset_value(&preset, key)).collect();
    if named.iter().any(inside) {
        return true;
    }
    let in_boot = [format!("/boot/vmlinuz-{name}"), format!("/boot/initramfs-{name}.img"), "/boot/grub".to_string()];
    !in_boot.iter().chain(&named).any(|path| path.starts_with("/boot/") && host.exists(path))
}

/// What a mkinitcpio preset sets a key to, without its quotes.
fn preset_value(preset: &str, key: &str) -> Option<String> {
    preset.lines().find_map(|line| {
        let rest = line.trim().strip_prefix(key)?.strip_prefix('=')?;
        Some(rest.trim_matches(['"', '\'']).to_string())
    })
}

/// Kernel packages an update left half written, seen without reading `/boot`: modules
/// unpacked but never indexed (a `kernel` folder and no `modules.dep`, or no
/// `modules.dep.bin`, the one modprobe reads, which depmod writes after it, at the
/// end of every kernel's install), or pacman's record of the package
/// left empty. A disk that filled during the kernel's own step left both on CachyOS:
/// the start-up files in `/boot` were the old kernel's, whose modules were gone, and
/// the computer stopped in emergency mode, while the page said only that an update
/// had not finished and, started from the long-term kernel, offered the broken one as
/// the way back.
fn unfinished_kernels(host: &dyn Host) -> Vec<String> {
    let mut out = Vec::new();
    for (name, release) in arch_kernels(host) {
        let folder = format!("/usr/lib/modules/{release}");
        let indexed = ["modules.dep", "modules.dep.bin"].iter().all(|name| {
            let index = format!("{folder}/{name}");
            host.exists(&index) && host.size(&index) != Some(0)
        });
        if host.list(&folder).iter().any(|entry| entry == "kernel") && !indexed {
            out.push(name);
        }
    }
    for record in host.list("/var/lib/pacman/local") {
        let mut parts = record.rsplitn(3, '-');
        let (Some(_), Some(_), Some(name)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let folder = format!("/var/lib/pacman/local/{record}");
        if crate::install::is_kernel_package(name)
            && host.list(&folder).iter().any(|f| f == "desc")
            && host.size(&format!("{folder}/desc")) == Some(0)
        {
            out.push(name.to_string());
        }
    }
    out
}

/// Kernel packages pacman still has a record of (by its folder's name, as only
/// `mtree` may be left in it) whose modules name no `pkgbase`: what a cut during the
/// kernel's own step leaves. (Their kernels went unseen, and Repair upgraded the only
/// kernel still working beside them, C11.)
fn lost_kernels(host: &dyn Host) -> Vec<String> {
    let named: Vec<String> = host
        .list("/usr/lib/modules")
        .iter()
        .filter_map(|release| host.read(&format!("/usr/lib/modules/{release}/pkgbase")))
        .map(|name| name.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_string())
        .collect();
    let mut lost: Vec<String> = host
        .list("/var/lib/pacman/local")
        .iter()
        .filter_map(|folder| {
            let mut parts = folder.rsplitn(3, '-');
            let (_, _, name) = (parts.next()?, parts.next()?, parts.next()?);
            Some(name.to_string())
        })
        .filter(|name| crate::install::is_kernel_package(name) && !named.contains(name))
        .collect();
    lost.sort();
    lost.dedup();
    lost
}

/// Is this kernel's image and start-up image where a boot loader takes them from?
/// `others`: the names of the other kernels here, whose unified images are not its own.
fn arch_kernel_whole(host: &dyn Host, name: &str, release: &str, others: &[&str]) -> bool {
    // An empty preset, as a full disk leaves it: mkinitcpio then builds nothing for
    // this kernel, and the next start has no start-up image (A19).
    let preset_path = format!("/etc/mkinitcpio.d/{name}.preset");
    if host.size(&preset_path) == Some(0) {
        return false;
    }
    // A file that is there with something in it: a full disk left a 0-byte
    // initramfs that passed for one (A15).
    let filled =
        |path: &str| host.size(path).is_some_and(|size| size > 0) || (host.exists(path) && host.size(path).is_none());
    let preset = host.read(&preset_path).unwrap_or_default();
    let value = |key: &str| preset_value(&preset, key);
    if value("default_uki").is_some_and(|uki| filled(&uki)) {
        return true;
    }
    let kernel = value("ALL_kver").unwrap_or_else(|| format!("/boot/vmlinuz-{name}"));
    let image = value("default_image").unwrap_or_else(|| format!("/boot/initramfs-{name}.img"));
    if filled(&kernel) && filled(&image) {
        return true;
    }
    let starts = |folder: &str, file: &str| {
        host.list(folder).iter().any(|f| f.starts_with(file) && filled(&format!("{folder}/{f}")))
    };
    // limine-mkinitcpio-hook: /boot/<machine-id>/<name>/vmlinuz…, initramfs…
    for token in host.list("/boot") {
        let folder = format!("/boot/{token}/{name}");
        if starts(&folder, "vmlinuz") && starts(&folder, "initramfs") {
            return true;
        }
    }
    // kernel-install (systemd-boot's): <ESP>/<entry token>/<release>/linux, initrd.
    for esp in ["/boot", "/efi", "/boot/efi"] {
        for token in host.list(esp) {
            let folder = format!("{esp}/{token}/{release}");
            if filled(&format!("{folder}/linux")) && filled(&format!("{folder}/initrd")) {
                return true;
            }
        }
        // A unified image, by its release or its name.
        // (`arch-linux-lts.efi` is linux-lts's, never linux's, where both are installed.)
        let theirs = |f: &str| others.iter().any(|other| other.contains(name) && f.contains(other));
        let folder = format!("{esp}/EFI/Linux");
        let own = |f: &String| f.ends_with(".efi") && (f.contains(release) || (f.contains(name) && !theirs(f)));
        if host.list(&folder).iter().any(|f| own(f) && filled(&format!("{folder}/{f}"))) {
            return true;
        }
    }
    false
}

/// What to choose in the boot menu if the computer does not start after an update:
/// the second kernel (the long-term one where there is one), and whether
/// limine-snapper-sync puts snapshots in that menu too (CachyOS). None with only one
/// kernel. Said in one line on the system's page.
///
/// Never the kernel running now (on linux-lts it said "choose linux-lts"), and never
/// one whose own files are missing: the one to choose is one that starts.
pub fn way_back(host: &dyn Host) -> Option<(String, bool)> {
    let kernels: Vec<String> = kernel_groups(host).into_iter().filter_map(|group| group.into_iter().next()).collect();
    if kernels.len() < 2 {
        return None;
    }
    let running = host
        .read("/proc/sys/kernel/osrelease")
        .and_then(|release| host.read(&format!("/usr/lib/modules/{}/pkgbase", release.trim())))
        .map(|name| name.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_string());
    let missing = arch_kernels_missing(host);
    let usable: Vec<&String> =
        kernels.iter().filter(|k| Some(k.as_str()) != running.as_deref() && !missing.contains(k)).collect();
    let other = usable.iter().find(|k| k.contains("lts")).or(usable.first())?;
    Some(((*other).clone(), host.has("limine-snapper-sync")))
}

/// The kernel running now, where another kernel's files are missing and its own are
/// not: the computer was started from the second kernel after the first failed
/// (CachyOS's Limine then goes on starting it, and nothing said so).
pub fn started_from_fallback(host: &dyn Host) -> Option<String> {
    let release = host.read("/proc/sys/kernel/osrelease")?;
    let running = host.read(&format!("/usr/lib/modules/{}/pkgbase", release.trim()))?;
    let running = running.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_string();
    let missing = arch_kernels_missing(host);
    (!missing.is_empty() && !missing.contains(&running)).then_some(running)
}

/// The kernel groups as the Arch scripts take them: each group's names, then `--`.
fn kernel_group_args(host: &dyn Host) -> Vec<String> {
    kernel_groups(host).into_iter().flat_map(|group| group.into_iter().chain(["--".to_string()])).collect()
}

/// Each installed kernel with its own modules, the kernel's package first: the
/// packages of its pkgbase (linux, linux-headers) and those that depend on it by name
/// (nvidia, zfs-linux, linux-cachyos-nvidia), from pacman's own records. Given to the
/// update and Repair as arguments, each group ended by `--`: they are installed one
/// group at a time (see `arch_root_sh!`).
pub fn kernel_groups(host: &dyn Host) -> Vec<Vec<String>> {
    let plain = |name: &str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "+-._@".contains(c));
    let mut kernels: Vec<String> = host
        .list("/usr/lib/modules")
        .iter()
        .filter_map(|release| host.read(&format!("/usr/lib/modules/{release}/pkgbase")))
        .map(|name| name.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_string())
        .filter(|name| plain(name) && !name.starts_with('-'))
        .collect();
    kernels.extend(lost_kernels(host));
    kernels.sort();
    kernels.dedup();
    if kernels.is_empty() {
        return Vec::new();
    }
    // Each installed package: its name, its pkgbase and what it depends on.
    let mut records: Vec<(String, String, Vec<String>)> = Vec::new();
    for folder in host.list("/var/lib/pacman/local") {
        let Some(desc) = host.read(&format!("/var/lib/pacman/local/{folder}/desc")) else { continue };
        let mut section = "";
        let (mut name, mut base, mut depends) = (String::new(), String::new(), Vec::new());
        for line in desc.lines().map(str::trim) {
            if line.starts_with('%') && line.ends_with('%') {
                section = line;
                continue;
            }
            match section {
                "%NAME%" if !line.is_empty() => name = line.to_string(),
                "%BASE%" if !line.is_empty() => base = line.to_string(),
                "%DEPENDS%" if !line.is_empty() => {
                    depends.push(line.split(['<', '>', '=', ':']).next().unwrap_or_default().trim().to_string())
                }
                _ => {}
            }
        }
        if plain(&name) {
            records.push((name, base, depends));
        }
    }
    kernels
        .iter()
        .map(|kernel| {
            let mut group = vec![kernel.clone()];
            for (name, base, depends) in &records {
                let own = base == kernel || depends.iter().any(|d| d == kernel);
                if own && name != kernel && !kernels.contains(name) && !group.contains(name) {
                    group.push(name.clone());
                }
            }
            group
        })
        .collect()
}

/// Has a cut or a full disk left a package's record empty? Its `desc` is missing or of
/// 0 bytes, or its `files` is empty while its `mtree` lists files. (A package with no
/// files of its own, as `base`, `gcc-libs` or `linux-firmware` are, always has an
/// empty `files`: counting those, every Arch said "An earlier update did not finish"
/// and was never offered its update.) pacman's own checks (`-Dk`, `-Qk`) call such
/// a system clean, and the next update then stops at thousands of "exists in
/// filesystem" conflicts. (By `find`, once, for the empty ones: the `files` lists are
/// too many to read.)
fn pacman_records_emptied(host: &dyn Host) -> bool {
    const LOCAL: &str = "/var/lib/pacman/local"; // (not shown)
    if record_left_aside(host) {
        return true;
    }
    let folders: Vec<String> = host.list(LOCAL).into_iter().filter(|name| name.matches('-').count() >= 2).collect();
    if folders.iter().any(|name| !host.exists(&format!("{LOCAL}/{name}/desc"))) {
        return true;
    }
    let args =
        [LOCAL, "-mindepth", "2", "-maxdepth", "2", "(", "-name", "desc", "-o", "-name", "files", ")", "-size", "0"];
    let Ok(out) = host.run_briefly("find", &args, 20) else { return false };
    if out.code != 0 {
        return false;
    }
    out.stdout.lines().map(str::trim).filter(|line| !line.is_empty()).any(|path| match path.strip_suffix("/files") {
        Some(folder) => mtree_lists_files(host, &format!("{folder}/mtree")),
        None => true,
    })
}

/// Is a record that a Repair moved aside still there, of a package pacman now knows
/// nothing of? (That Repair was cut off, or could not fetch the package. Every update
/// then stops at files that "exist in filesystem"; Repair puts the record back.) Not
/// one the person has removed since, by pacman's log.
fn record_left_aside(host: &dyn Host) -> bool {
    let name = |folder: &str| folder.rsplitn(3, '-').nth(2).map(str::to_string);
    let aside: Vec<String> =
        host.list("/var/lib/pacman/crumpet-aside").iter().filter_map(|folder| name(folder)).collect();
    if aside.is_empty() {
        return false;
    }
    let known: Vec<String> = host.list("/var/lib/pacman/local").iter().filter_map(|folder| name(folder)).collect();
    let log = host.read("/var/log/pacman.log").unwrap_or_default();
    aside.iter().filter(|name| !known.contains(name)).any(|name| {
        const DONE: [&str; 5] = ["installed", "upgraded", "reinstalled", "downgraded", "removed"]; // (not shown)
        let last = log.lines().rev().find_map(|line| {
            let words: Vec<&str> = line.split_whitespace().take(4).collect();
            match words.as_slice() {
                [_, "[ALPM]", done, package] if package == name && DONE.contains(done) => Some(done.to_string()),
                _ => None,
            }
        });
        last.as_deref() != Some("removed")
    })
}

/// Does a package's `mtree` (gzip'd) list a file of its own, beyond the archive's
/// `.PKGINFO` and the like?
fn mtree_lists_files(host: &dyn Host, mtree: &str) -> bool {
    const LISTS: &str = "gzip -dc \"$1\" 2>/dev/null | grep -q '^[.]/[^.]'"; // (not shown)
    host.run_briefly("sh", &["-c", LISTS, "sh", mtree], 20).is_ok_and(|out| out.code == 0)
}

/// Does snapper keep snapshots of the system here (CachyOS, openSUSE, and Arch where it
/// was set up)? Its snapshots of `/` are in `/.snapshots`.
fn snapshots_kept(host: &dyn Host) -> bool {
    host.has("snapper") && !host.list("/.snapshots").is_empty()
}

/// Did pacman begin changing the system and not finish? Its own log says each
/// transaction's start and end (`[ALPM] transaction started` / `completed`); the
/// last one started and never completed was cut off, or failed part way: "failed" is
/// written only once it had begun, by a disk that filled while a package was unpacked,
/// say, and what was half written then stays so. Repair, once it is done, ends it with
/// a line of its own, or by a transaction that completes.
fn pacman_unfinished(host: &dyn Host) -> bool {
    let Some(log) = host.read("/var/log/pacman.log") else { return false };
    const STARTED: &str = "[ALPM] transaction started"; // (not shown)
    const COMPLETED: &str = "[ALPM] transaction completed"; // (not shown)
    const REPAIRED: &str = "[CRUMPET] repair completed"; // (not shown)
    let mut open = false;
    for line in log.lines() {
        if line.contains(STARTED) {
            open = true;
        } else if line.contains(COMPLETED) || line.contains(REPAIRED) {
            open = false;
        }
    }
    open
}

/// The second kernel worth having on this Arch system, where it has only one: if an
/// update leaves the usual kernel unable to start, the computer's start-up menu still
/// offers this one. Arch's long-term kernel, CachyOS's own on CachyOS. None where a
/// second is already there, or off Arch. (Each installed kernel names its package
/// beside its modules: `/usr/lib/modules/<release>/pkgbase`.)
pub fn fallback_kernel(host: &dyn Host, platform: &Platform) -> Option<&'static str> {
    let linux = platform.linux.as_ref().filter(|l| l.family == crumpet_fetch::platform::LinuxFamily::Arch)?;
    let mut kernels: Vec<String> = host
        .list("/usr/lib/modules")
        .iter()
        .filter_map(|release| host.read(&format!("/usr/lib/modules/{release}/pkgbase")))
        .map(|name| name.trim().to_string())
        .collect();
    kernels.sort();
    kernels.dedup();
    let cachyos = linux.distro.to_lowercase().contains("cachyos");
    let (lts, usual) = match cachyos {
        true => ("linux-cachyos-lts", "linux-cachyos"), // (not shown)
        false => ("linux-lts", "linux"),                // (not shown)
    };
    match kernels.as_slice() {
        [only] if only == lts => Some(usual),
        [_] => Some(lts),
        _ => None,
    }
}

/// What installing `name` with pacman would bring: how many other packages, and how
/// much comes down for all of them, in bytes (`pacman -Sp`, which only prints what it
/// would do: no password, nothing changed). `--needed`: what is already here is not
/// counted. None where pacman could not say, or would install nothing.
pub fn pacman_brings(host: &dyn Host, name: &str) -> Option<(usize, u64)> {
    let plain = !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "+-._@".contains(c));
    if !plain {
        return None;
    }
    let out = host.run_briefly("pacman", &["-Sp", "--needed", "--print-format", "%n %s", "--", name], 30).ok()?;
    if out.code != 0 {
        return None;
    }
    let listed: Vec<(&str, u64)> = out
        .stdout
        .lines()
        .filter_map(|line| {
            let (package, size) = line.trim().split_once(' ')?;
            Some((package, size.trim().parse().ok()?))
        })
        .collect();
    if listed.is_empty() {
        return None;
    }
    let others = listed.iter().filter(|(package, _)| *package != name).count();
    Some((others, listed.iter().map(|(_, size)| size).sum()))
}

/// The `.pacnew` files under `/etc`: new settings an update left beside the ones the
/// person changed. (What `find` could not read is passed over; it still lists what it
/// could, as `pacdiff` does.)
fn pacnew_files(host: &dyn Host) -> Vec<String> {
    let Ok(out) = host.run_briefly("find", &["/etc", "-xdev", "-name", "*.pacnew"], 20) else { return Vec::new() };
    let mut files: Vec<String> =
        out.stdout.lines().map(str::trim).filter(|line| line.ends_with(".pacnew")).map(str::to_string).collect();
    files.sort();
    files
}

/// Which Windows this is, and its release ("24H2"): from the registry, where
/// `ProductName` says "Windows 10" on Windows 11 too, so a computer's is told by its
/// build (22000 and later are 11) and a server's (`InstallationType` "Server") by
/// that name. `ver` is `cmd /C ver`'s "10.0.26100.2314". [The keys as Microsoft
/// documents them; not read on a real Windows here.]
fn windows_name(host: &dyn Host, ver: Option<&str>) -> (Option<String>, Option<String>) {
    const KEY: &str = "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"; // (not shown)
    let value = |name: &str| -> Option<String> {
        let out = host.run_briefly("reg", &["query", KEY, "/v", name], 10).ok()?;
        out.stdout.lines().find_map(|line| line.split_once("REG_SZ").map(|(_, value)| value.trim().to_string()))
    };
    let build = ver.and_then(|ver| ver.split('.').nth(2)).and_then(|build| build.parse::<u32>().ok());
    let name = match value("InstallationType").as_deref() {
        Some("Server") => value("ProductName").filter(|name| name.starts_with("Windows Server")), // (not shown)
        _ => build.map(|build| if build >= 22000 { "Windows 11" } else { "Windows 10" }.to_string()), // (not shown)
    };
    (name, value("DisplayVersion"))
}

/// When this Arch system's last whole update that went through began, by pacman's log
/// (`[2026-12-08T15:42:33+0100] [PACMAN] starting full system upgrade`, then `[ALPM]
/// transaction completed`), in seconds since 1970: news published since then is news
/// to the person. One that stopped, or only downloaded (`-Syuw` logs the same start),
/// does not count: the news it should have shown is still news. None where the log
/// has none.
pub fn last_full_update(host: &dyn Host) -> Option<i64> {
    let log = host.read("/var/log/pacman.log")?;
    const STARTED: &str = "starting full system upgrade"; // (not shown)
    const COMPLETED: &str = "[ALPM] transaction completed"; // (not shown)
    let (mut begun, mut done) = (None, None);
    for line in log.lines() {
        if line.contains(STARTED) {
            begun =
                line.strip_prefix('[').and_then(|rest| rest.split(']').next()).and_then(crumpet_fetch::news::moment);
        } else if line.contains(COMPLETED) && begun.is_some() {
            done = begun.take();
        }
    }
    done
}

/// Is a program of this name running? Not known (no `pgrep` here) counts as no.
fn running(host: &dyn Host, name: &str) -> bool {
    host.run_briefly("pgrep", &["-x", name], 5).is_ok_and(|out| out.code == 0)
}

/// Is this tool installing something right now, by its lock and its process? (A
/// lock without its tool running is one left by a cut, which Repair is for.)
fn updating_now(host: &dyn Host, manager: Manager) -> bool {
    match manager {
        Manager::Pacman => pacman_at_work(host).is_some(),
        Manager::Apt => {
            apt_lock_held(host)
                && ["apt", "apt-get", "dpkg", "aptitude", "unattended-upgr"].iter().any(|name| running(host, name))
        }
        Manager::Dnf => ["dnf", "dnf5", "dnf-automatic"].iter().any(|name| running(host, name)),
        Manager::Zypper => running(host, "zypper"),
        Manager::Apk => running(host, "apk"),
        _ => false,
    }
}

/// The locks dpkg and apt take while they change anything.
const APT_LOCKS: [&str; 3] = ["/var/lib/dpkg/lock-frontend", "/var/lib/dpkg/lock", "/var/lib/apt/lists/lock"]; // (not shown)

/// Is one of apt's and dpkg's locks held right now? By the kernel's list of locks
/// (`/proc/locks`, which anybody may read), for the files' own numbers on the disk:
/// they are root's, so the person cannot try to take them to see.
/// [The format of /proc/locks as Linux documents it; tested with stand-in files.]
fn apt_lock_held(host: &dyn Host) -> bool {
    let Some(locks) = host.read("/proc/locks") else { return false };
    let held: Vec<&str> = locks.lines().filter_map(|line| line.split_whitespace().nth(5)).collect();
    APT_LOCKS.iter().any(|path| {
        let Ok(said) = host.run_briefly("stat", &["-c", "%i", path], 5) else { return false };
        let inode = said.stdout.trim().to_string();
        !inode.is_empty() && held.iter().any(|at| at.rsplit(':').next() == Some(inode.as_str()))
    })
}

/// What dpkg's own list of packages says was left part way: those it must have
/// installed again ("reinstall required"), and those left unpacked or half set up.
/// Read from `/var/lib/dpkg/status`, which anybody may read (`dpkg --audit` needs
/// dpkg's lock, which only root may check), with dpkg's journal over it
/// (`/var/lib/dpkg/updates/0001`…): dpkg writes each change there first and folds them
/// into the status file only later, so after a power cut the package it was unpacking
/// is often marked only there. (The status file alone said nothing was left after
/// such cuts on Debian, Ubuntu and Mint, and the first Repair named nothing.)
pub fn dpkg_left(host: &dyn Host) -> (Vec<String>, Vec<String>) {
    const STATUS: &str = "/var/lib/dpkg/status"; // (not shown)
    const JOURNAL: &str = "/var/lib/dpkg/updates"; // (not shown)
    let mut journal: Vec<String> = host
        .list(JOURNAL)
        .into_iter()
        .filter(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()))
        .collect();
    journal.sort();
    let texts =
        host.read(STATUS).into_iter().chain(journal.iter().filter_map(|name| host.read(&format!("{JOURNAL}/{name}"))));
    // (Each package and architecture once: a later word on it stands over an earlier.)
    let mut states: Vec<((String, String), String)> = Vec::new();
    for text in texts {
        for entry in text.split("\n\n") {
            let field = |name: &str| entry.lines().find_map(|line| line.strip_prefix(name)).map(str::trim);
            let (Some(package), Some(state)) = (field("Package:"), field("Status:")) else { continue };
            let key = (package.to_string(), field("Architecture:").unwrap_or_default().to_string());
            match states.iter_mut().find(|(known, _)| *known == key) {
                Some((_, known)) => *known = state.to_string(),
                None => states.push((key, state.to_string())),
            }
        }
    }
    let (mut reinstall, mut unfinished) = (Vec::new(), Vec::new());
    for ((package, _), state) in &states {
        let words: Vec<&str> = state.split_whitespace().collect();
        let list = if words.get(1) == Some(&"reinstreq") {
            &mut reinstall
        } else if words.get(2).is_some_and(|now| {
            ["half-installed", "unpacked", "half-configured", "triggers-awaited", "triggers-pending"].contains(now)
        }) {
            &mut unfinished
        } else {
            continue;
        };
        if !list.contains(package) {
            list.push(package.clone());
        }
    }
    (reinstall, unfinished)
}

/// The program that is changing the system's packages through pacman's lock right now,
/// if any: pacman, or one with pacman's library in it and no pacman to be seen
/// (PackageKit for Discover and GNOME Software, Manjaro's pamac). Each of them can also
/// sit idle for minutes with no lock, which is nobody's business: the lock has to be
/// there, and the program has to have been running when it was made (one started since,
/// as PackageKit is at every sign-in, did not make it: the power went, and it stayed).
/// The person may not see who has the file open; the root scripts can, and look again
/// (`others` in `arch_root_sh!`), which also finds a program not named here.
/// [That `pamac` run as root takes the lock itself is assumed; none of Manjaro's was tried.]
fn pacman_at_work(host: &dyn Host) -> Option<&'static str> {
    if !host.exists(PACMAN_LOCK) {
        return None;
    }
    let locked = host.modified(PACMAN_LOCK);
    ["pacman", "packagekitd", "pamac-daemon", "pamac"] // (not shown)
        .into_iter()
        .find(|name| running(host, name) && !locked.is_some_and(|locked| began_after(host, name, locked)))
}

/// Did every running program of this name begin after `moment` (seconds since 1970)?
/// Not known counts as no.
fn began_after(host: &dyn Host, name: &str, moment: u64) -> bool {
    // (`etimes` counts whole seconds; a few are allowed for.)
    const NEAR: u64 = 5;
    let Ok(out) = host.run_briefly("ps", &["-C", name, "-o", "etimes="], 5) else { return false };
    let Some(oldest) = out.stdout.lines().filter_map(|line| line.trim().parse::<u64>().ok()).max() else {
        return false;
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |now| now.as_secs());
    now.saturating_sub(oldest) > moment + NEAR
}

/// pacman's lock is there, and nothing that runs can be holding it: left behind.
fn pacman_lock_is_stale(host: &dyn Host) -> bool {
    host.exists(PACMAN_LOCK) && pacman_at_work(host).is_none()
}

/// What an update that was cut off has left to put right, if anything.
fn repair_wanted(host: &dyn Host, report: &Report, problems: &[String]) -> Option<Repair> {
    let has = |manager: Manager| report.managers.contains(&manager);
    if has(Manager::Apt) {
        // dpkg writes what it is about to do here and takes it away when done; and
        // it lists what it left half set up.
        let journal = host.list("/var/lib/dpkg/updates").iter().any(|name| name.bytes().all(|b| b.is_ascii_digit()));
        let (reinstall, unfinished) = dpkg_left(host);
        // (And dpkg's own audit, where it may look: as root, or a stand-in.)
        let audit = || host.run_briefly("dpkg", &["--audit"], 30).is_ok_and(|out| !out.stdout.trim().is_empty());
        if journal || !reinstall.is_empty() || !unfinished.is_empty() || audit() {
            return Some(Repair::Dpkg);
        }
    }
    // (Nothing of pacman's while another program is changing the packages: a start-up
    // image taken away for a moment, a transaction begun and not ended, a record not
    // yet written are its work going on, and a repair beside it would spoil it.)
    if has(Manager::Pacman) && pacman_at_work(host).is_none() {
        // The kernels first: without them the computer does not start.
        if !arch_kernels_missing(host).is_empty() {
            return Some(Repair::ArchKernels);
        }
        if pacman_lock_is_stale(host) {
            return Some(Repair::PacmanLock);
        }
        if (pacman_unfinished(host) || pacman_records_emptied(host)) && !running(host, "pacman") {
            return Some(Repair::PacmanUnfinished);
        }
    }
    if has(Manager::Dnf) && problems.iter().any(|problem| problem == RPMDB_UNREADABLE) {
        return Some(Repair::Rpmdb);
    }
    // (dnf's own check of what it has installed: it ends with an error and names
    // them where packages are recorded twice.) [dnf5's output read from its manual;
    // the 455 duplicates were seen by hand on Fedora 45, not through this code.]
    if has(Manager::Dnf) && !running(host, "dnf") && !running(host, "dnf5") {
        const DUPLICATE: &str = "duplicate"; // (not shown)
        let said = |out: &Output| format!("{}{}", out.stdout, out.stderr).to_lowercase();
        let duplicates = host
            .run_briefly("dnf", &["check", "--duplicates"], 60)
            .is_ok_and(|out| out.code != 0 && said(&out).contains(DUPLICATE));
        if duplicates {
            return Some(Repair::DnfDuplicates);
        }
    }
    None
}

/// Put right what a cut-off update left. `line` receives what the tool prints.
pub fn repair(host: &dyn Host, repair: Repair, line: &mut dyn FnMut(&str)) -> Result<()> {
    // (Asked again now, before the password: the check may be from a while ago.)
    if program_is_arch(repair) && pacman_at_work(host).is_some() {
        return Err(busy(Manager::Pacman.label()));
    }
    let (program, mut args) = repair.command();
    // Packages dpkg must have installed again: given to the repair by name, as
    // arguments of its own (never spliced into its text). `dpkg --configure -a`
    // stops at them, and `apt-get -f install` cannot mend them either.
    let reinstall = match repair {
        Repair::Dpkg => dpkg_left(host).0,
        Repair::PacmanLock | Repair::ArchKernels | Repair::PacmanUnfinished => kernel_group_args(host),
        _ => Vec::new(),
    };
    if !reinstall.is_empty() {
        args.push("sh");
        args.extend(reinstall.iter().map(String::as_str));
    }
    let (program, args) = match (program, is_root(host)) {
        ("pkexec", true) => (args[0], args[1..].to_vec()),
        _ => (program, args),
    };
    if program == "pkexec" && !host.has("pkexec") {
        return Err(crate::said::no_password_prompt());
    }
    // What went wrong, and what could not be put back, by its own words.
    let mut wrong: Vec<String> = Vec::new();
    let mut left: Vec<String> = Vec::new();
    let mut hear = |text: &str| {
        if let Some(package) = text.trim().strip_prefix(NOT_PUT_BACK).map(|p| p.trim().to_string()) {
            if !left.contains(&package) {
                left.push(package);
            }
        } else if let Some(at) = text.find("error: ").filter(|at| *at == 0 || text.contains("[y/N]")) {
            // (Also after a question pacman answered itself, on the same line.)
            wrong.push(text[at..].trim().to_string());
        } else if text.starts_with(":: unable to satisfy") && wrong.len() == 1 {
            // (not shown) What it is that could not be met, on the line after.
            wrong[0] = format!("{} {}", wrong[0], text.trim_start_matches([':', ' ']).trim());
        }
        line(text);
    };
    match host.stream(program, &args, &mut hear)? {
        0 => Ok(()),
        // (126: its prompt was closed; 127: not allowed, the password refused three times
        // over among them, which "wasn't given" misreported.)
        126 if program == "pkexec" => Err(crate::said::password_not_given_for_system()),
        127 if program == "pkexec" => Err(crate::said::password_refused_for_system()),
        // (Every step ran, three times over, and dpkg or apt still finds something
        // wrong: said as that, not as a code.)
        DPKG_NOT_SOUND if repair == Repair::Dpkg => {
            Err(Error::Unsupported("The repair did not put it right. The log shows what it said.".to_string()))
        }
        // Arch's: stopped before anything on a nearly full disk, or a kernel still not
        // whole (checked as root, where /boot can be read).
        ROOM_DROPPED if program_is_arch(repair) => Err(crate::said::disk_full_for_repair()),
        ROOM_WENT_PART if program_is_arch(repair) => {
            Err(crate::said::room_went(false, room_at(host, "/").map_or(0, |(free, _)| free), ROOM_TO_INSTALL, true))
        }
        KERNEL_NOT_WHOLE if program_is_arch(repair) => Err(crate::said::kernel_files_missing()),
        OTHER_AT_WORK if program_is_arch(repair) => Err(busy(Manager::Pacman.label())),
        NOT_ALL_PUT_BACK if program_is_arch(repair) => Err(crate::said::not_put_back(&left.join(", "))),
        // (The first thing pacman said is the reason; what follows is often its result.)
        1 if program_is_arch(repair) && !wrong.is_empty() => {
            let tool = Manager::Pacman.label();
            Err(known_failure(tool, &wrong.join("\n"))
                .unwrap_or_else(|| crate::said::repair_stopped(tool, wrong[0].trim())))
        }
        code => Err(Error::Unsupported(format!(
            "The repair stopped with an error (code {code}). The details show what it said."
        ))),
    }
}

fn program_is_arch(repair: Repair) -> bool {
    matches!(repair, Repair::PacmanLock | Repair::ArchKernels | Repair::PacmanUnfinished)
}

const RPMDB_UNREADABLE: &str = "The system's list of installed packages could not be read.";

/// Switch off the software sources that stop every update, as
/// `said::broken_source` named them (`apt_sources::Declared::word`, one per line):
/// each entry alone, in its own file (its suite taken out of its deb822 stanza, or
/// `Enabled: no` there where nothing else is left of it; a one-line entry made a
/// comment), which the person can switch on again; never the system's own archive; a file apt could
/// not read at all renamed `….disabled`, which apt passes over. One password for all
/// of them. The files are read here, as the person, and written whole as root.
pub fn switch_off_source(host: &dyn Host, words: &str) -> Result<()> {
    let not_here = || Error::Unsupported("That is not a software source that can be switched off here.".to_string());
    let all = apt_sources::Declared::from_words(words).ok_or_else(not_here)?;
    if all.iter().filter_map(|declared| declared.failed.as_ref()).any(|f| apt_sources::is_the_system_s(host, f)) {
        return Err(not_here());
    }
    let mut files: Vec<&str> = all.iter().map(|declared| declared.file.as_str()).collect();
    files.dedup();
    let mut steps: Vec<String> = Vec::new();
    for file in files {
        let here: Vec<&apt_sources::Declared> = all.iter().filter(|declared| declared.file == file).collect();
        if here.iter().any(|declared| declared.failed.is_none()) {
            steps.extend(["off".to_string(), file.to_string(), String::new()]);
            continue;
        }
        let failed: Vec<apt_sources::Failed> = here.iter().filter_map(|declared| declared.failed.clone()).collect();
        let text = host.read(file).ok_or_else(not_here)?;
        // (Already off, by the person or an earlier press: nothing to write.)
        if let Some(new) = apt_sources::switch_off(file, &text, &failed) {
            steps.extend(["write".to_string(), file.to_string(), new]);
        }
    }
    if steps.is_empty() {
        return Ok(());
    }
    let mut args: Vec<&str> = vec!["sh", "-c", SWITCH_OFF_SOURCES, "sh"];
    args.extend(steps.iter().map(String::as_str));
    let (program, args) = match is_root(host) {
        true => ("sh", args[1..].to_vec()),
        false => ("pkexec", args),
    };
    match host.stream(program, &args, &mut |_| {})? {
        0 => Ok(()),
        // (126: its prompt was closed; 127: not allowed, the password refused three times
        // over among them, which "wasn't given" misreported.)
        126 if program == "pkexec" => Err(crate::said::password_not_given_for_system()),
        127 if program == "pkexec" => Err(crate::said::password_refused_for_system()),
        code => Err(Error::Unsupported(format!("The source could not be switched off (code {code})."))),
    }
}

/// Turn on Arch's multilib repository, with one password: its two lines in
/// pacman.conf uncommented (`[multilib]` and its `Include`, nothing else; the file as
/// it was kept beside it as `pacman.conf.crumpet-old`), then pacman's lists fetched
/// again so that it knows the packages. Installing one afterwards updates the system
/// first, as any install does where the lists are ahead (`os::lists_ahead`).
pub fn turn_on_multilib(host: &dyn Host) -> Result<()> {
    let (program, args): (&str, Vec<&str>) = match is_root(host) {
        true => ("sh", vec!["-c", MULTILIB_ON]),
        false => ("pkexec", vec!["sh", "-c", MULTILIB_ON]),
    };
    if program == "pkexec" && !host.has("pkexec") {
        return Err(crate::said::no_password_prompt());
    }
    match host.stream(program, &args, &mut |_| {})? {
        0 => Ok(()),
        126 if program == "pkexec" => Err(crate::said::password_not_given_for_system()),
        127 if program == "pkexec" => Err(crate::said::password_refused_for_system()),
        code => Err(Error::Unsupported(format!("Multilib could not be turned on (code {code})."))),
    }
}

/// Run as root by `turn_on_multilib`. Its paths start at `$CRUMPET_TEST_ROOT` (unset as
/// root) for tests. The new file is readable by everyone, whatever umask reaches this:
/// pacman reads it as the person too, for every check. Fixed text.
const MULTILIB_ON: &str = "umask 022; R=${CRUMPET_TEST_ROOT:-}; c=\"$R/etc/pacman.conf\"; \
    awk 'BEGIN { m = 0 } \
        /^[[:space:]]*#[[:space:]]*\\[multilib\\][[:space:]]*$/ { print \"[multilib]\"; m = 1; next } \
        /^[[:space:]]*#?[[:space:]]*\\[/ { m = 0 } \
        m && /^[[:space:]]*#[[:space:]]*Include[[:space:]]*=/ { sub(/^[[:space:]]*#[[:space:]]*/, \"\"); print; m = 0; next } \
        { print }' \"$c\" > \"$c.crumpet-new\" || exit 1; \
    grep -qx '\\[multilib\\]' \"$c.crumpet-new\" || { rm -f \"$c.crumpet-new\"; exit 1; }; \
    chmod 644 \"$c.crumpet-new\" && cp -p \"$c\" \"$c.crumpet-old\" && mv -f \"$c.crumpet-new\" \"$c\" || exit 1; \
    pacman -Sy --noconfirm"; // (not shown)

/// Run as root by `switch_off_source`, with its steps after the text in threes:
/// `write <file> <its new text>` (written beside it, then moved over it, so apt never
/// reads half a file) or `off <file> ""`. Fixed text; nothing is spliced into it.
const SWITCH_OFF_SOURCES: &str = "while [ $# -ge 3 ]; do \
    case \"$1\" in \
        write) printf '%s' \"$3\" > \"$2.crumpet-new\" && chmod 644 \"$2.crumpet-new\" && mv -f -- \"$2.crumpet-new\" \"$2\" || exit 1 ;; \
        off) mv -f -- \"$2\" \"$2.disabled\" || exit 1 ;; \
    esac; shift 3; done"; // (not shown)

/// The line of what apt said that says why it stopped: a file two packages both
/// have ("trying to overwrite '/usr/bin/nano', which is also in package nano"), no
/// room, a package it could not set up; else its last error line.
fn apt_cause(said: &str) -> String {
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let marks = ["trying to overwrite", "no space left", "error processing", "dependency problems"]; // (not shown)
    let at = lines
        .iter()
        .position(|line| marks.iter().any(|mark| line.to_lowercase().contains(mark)))
        .or_else(|| lines.iter().rposition(|line| line.starts_with("E:") || line.starts_with("error:")));
    let Some(at) = at else { return String::new() };
    // dpkg says what went wrong on the line under one that ends with a colon
    // ("…crumpet-demo-tool_2.0.deb (--unpack):", then "trying to overwrite
    // '/usr/bin/nano', which is also in package nano"): the two as one.
    match lines.get(at + 1) {
        Some(next) if lines[at].ends_with(':') && !next.starts_with("E:") && !next.starts_with("W:") => {
            format!("{} {next}", lines[at])
        }
        _ => lines[at].to_string(),
    }
}

/// A software source apt could not read, which stops every update: named by its
/// address and suite as apt said them, and by the file that declares it, which is
/// looked for (apt 2.8 to 3.2 never name it), with the way to switch that entry off.
/// A file apt could not read at all ("Malformed entry") is named itself.
fn apt_source_broken(host: &dyn Host, said: &str) -> Option<Error> {
    if let Some(file) = apt_sources::malformed(said) {
        let whole = apt_sources::Declared { file: file.clone(), failed: None };
        let off = apt_sources::Declared::from_words(&whole.word()).map(|_| whole.word());
        return Some(crate::said::broken_source(&file, off.as_deref()));
    }
    let failed = apt_sources::failed(said);
    if failed.is_empty() {
        return None;
    }
    // The system's own archive, for the release it is: a server's bad moment, which goes
    // by itself. Never offered to be switched off, which would end the system's updates.
    // One that was added is named first, as it is the one that can be done something about.
    let (own, failed): (Vec<_>, Vec<_>) = failed.into_iter().partition(|f| apt_sources::is_the_system_s(host, f));
    if failed.is_empty() {
        let named: Vec<String> = own.iter().map(|f| format!("{} {}", f.address, f.suite)).collect();
        return Some(crate::said::system_source_unread(&named.join("; ")));
    }
    let declared = apt_sources::declared(host, &failed);
    let named: Vec<String> = failed
        .iter()
        .map(|f| {
            let file = declared.iter().find(|d| d.failed.as_ref() == Some(f)).map(|d| d.file.as_str());
            match file {
                Some(file) => format!("{} {} ({file})", f.address, f.suite),
                None => format!("{} {}", f.address, f.suite),
            }
        })
        .collect();
    let words: Vec<String> = declared.iter().map(apt_sources::Declared::word).collect();
    let off = (!words.is_empty()).then(|| words.join("\n"));
    Some(crate::said::broken_source(&named.join("; "), off.as_deref()))
}

/// A failure a tool explained itself, in a plain sentence: what it printed is looked
/// through for the few things that go wrong most. `None` where it said none of them.
fn known_failure(tool: &str, said: &str) -> Option<Error> {
    let plain = |text: String| Some(Error::Unsupported(text));
    let said_as_written = said;
    let said = said.to_ascii_lowercase();
    let any = |words: &[&str]| words.iter().any(|word| said.contains(word));
    let cut_off = ["dpkg was interrupted", "dpkg --configure -a"]; // (not shown)
    if any(&cut_off) {
        return Some(crate::said::cut_off());
    }
    const DATABASE: [&str; 3] = ["rpmdb", "rpm database", "packages database"]; // (not shown)
    const UNREADABLE: [&str; 4] = ["corrupt", "cannot open", "failed to open", "error: db"]; // (not shown)
    if any(&DATABASE) && any(&UNREADABLE) {
        return plain(RPMDB_UNREADABLE.to_string());
    }
    if any(&[
        "could not get lock",               // (not shown)
        "unable to lock database",          // (not shown)
        "unable to acquire the dpkg",       // (not shown)
        "system management is locked",      // (not shown)
        "waiting for process",              // (not shown)
        "another app is currently holding", // (not shown)
    ]) {
        return Some(busy(tool));
    }
    // (pacman's "could not extract … (Write failed)" and dnf's "Curl error (23)",
    // a download that could not be written, are a full disk too.)
    const FULL: [&str; 5] =
        ["no space left on device", "not enough free", "insufficient space", "(write failed)", "curl error (23)"]; // (not shown)
    if any(&FULL) {
        return Some(crate::said::no_room_for_updates());
    }
    if any(&[
        "temporary failure in name resolution", // (not shown)
        "could not resolve",                    // (not shown)
        "network is unreachable",               // (not shown)
        "failed to connect",                    // (not shown)
        "connection timed out",                 // (not shown)
        "curl error (6)",                       // (not shown)
        "curl error (7)",                       // (not shown)
        "all mirrors were tried",               // (not shown)
        "failed retrieving file",               // (not shown)
    ]) {
        return plain("The updates could not be fetched: the network could not be reached.".to_string());
    }
    // Two packages that want the same file, or will not be installed together:
    // found before anything is changed (pacman, dnf). Said, with the tool's line.
    const CONFLICT: [&str; 5] = [
        "exists in filesystem",             // (not shown)
        "conflicting files",                // (not shown)
        "conflicts with file from package", // (not shown)
        "conflicting dependencies",         // (not shown)
        "are in conflict",                  // (not shown)
    ];
    if any(&CONFLICT) {
        // (The last such line: pacman names the files after its summary line.)
        let original = said_as_written.lines().map(str::trim).rev().find(|line| {
            let small = line.to_ascii_lowercase();
            CONFLICT.iter().any(|word| small.contains(word))
        });
        return Some(crate::said::conflict(tool, original.unwrap_or_default()));
    }
    None
}

/// Another program is installing or updating through this tool: it is waited for.
fn busy(tool: &str) -> Error {
    Error::Unsupported(format!("{tool} is busy: another updater is running. Try again when it has finished."))
}

/// What the person told pacman to hold back (`IgnorePkg`, `IgnoreGroup`) and something
/// newer waits for, by what `pacman -Qu` printed; and, where one of them is a kernel or
/// belongs to one, all that belongs to that kernel, which the update leaves alone too
/// (see `leave` in `arch_root_sh!`).
fn pacman_held(host: &dyn Host, listed: &str) -> Vec<String> {
    let mut held: Vec<String> = listed
        .lines()
        .filter(|line| line.trim_end().ends_with("[ignored]")) // (not shown)
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_string)
        .collect();
    if held.is_empty() {
        return held;
    }
    let waiting: Vec<String> = parse_pacman(listed).into_iter().map(|p| p.name).collect();
    let kernels = kernel_groups(host);
    let of_theirs: Vec<String> = kernels
        .iter()
        .filter(|group| group.iter().any(|name| held.contains(name)))
        .flatten()
        .filter(|name| waiting.contains(name))
        .cloned()
        .collect();
    held.extend(of_theirs);
    held.sort();
    held.dedup();
    held
}

/// Are pacman's package lists newer than what is installed? Arch's packages are
/// built against each other as they stand that day. With the lists refreshed and
/// the system not yet updated (a `pacman -Sy`, or an update that fetched the lists
/// and then failed), installing one package brings in a version built for
/// libraries this system does not have yet, and it, or what it replaces a library
/// of, stops working: Arch calls it a partial upgrade and says never to. Asked of
/// pacman's own lists, not of `checkupdates`, whose lists are a copy kept apart.
/// [The answer was read on Arch with nothing ahead; an install was not refused for
/// real.]
pub fn lists_ahead(host: &dyn Host) -> bool {
    host.run_briefly("pacman", &["-Qu"], 30).is_ok_and(|out| {
        // (What is held back waits for good, and is no reason to refuse.)
        let held = pacman_held(host, &out.stdout);
        parse_pacman(&out.stdout).iter().any(|p| !held.contains(&p.name))
    })
}

// (What is said instead of installing, then: `said::update_first`.)

/// Installing one package with apt or apk goes by the lists on disk: with none (a fresh
/// Ubuntu, Debian or postmarketOS) nothing is found, and with old ones the version they name
/// may be gone from the server ("404 Not Found"). Where `command` is such an install and the
/// lists are more than a day old, this is the shell text to run before it, which fetches them:
/// as root, with the same password. A list that cannot be fetched stops nothing, for the
/// install says itself what it misses; what the fetching says goes to standard output, so
/// that it is not taken for what the install failed of. (dnf and zypper look for newer lists themselves;
/// for Arch see [`lists_ahead`].)
pub(crate) fn fresh_lists_first(host: &dyn Host, command: &[&str], now: u64) -> Option<&'static str> {
    // (apt waits for others where it installs, not where it fetches the lists: a new Ubuntu
    // fetches them by itself in its first minutes. So it is asked again for up to two
    // minutes while the lists' own lock is held, by the kernel's list of locks: see
    // `apt_lock_held`. Any other failure is not waited on.) [Tried with apt 2.8.]
    const APT: &str = "i=0; until apt-get update 2>&1; do [ $i -lt 40 ] && \
        grep -qs \":$(stat -c %i /var/lib/apt/lists/lock) 0 EOF\" /proc/locks || break; \
        i=$((i+1)); sleep 3; done; "; // (not shown)
    const APK: &str = "{ apk update && touch /var/cache/apk; } 2>&1; "; // (not shown)
    let is_list: fn(&str) -> bool;
    let (folder, stamp, text) = match command {
        ["apt-get", "install", ..] => {
            is_list = |file| file.ends_with("_Packages") || file.contains("_Packages.");
            ("/var/lib/apt/lists", "/var/lib/apt/periodic/update-success-stamp", APT)
            // (not shown)
        }
        ["apk", "add", ..] => {
            is_list = |file| file.starts_with("APKINDEX.") && file.ends_with(".tar.gz");
            ("/var/cache/apk", "/var/cache/apk", APK) // (not shown)
        }
        _ => return None,
    };
    let fetched = [folder, stamp].iter().filter_map(|path| host.modified(path)).max().unwrap_or(0);
    let fresh = host.list(folder).iter().any(|file| is_list(file)) && now.saturating_sub(fetched) < 86_400;
    (!fresh).then_some(text)
}

// ---- before an update ---------------------------------------------------------------

/// Whether the device is running on its battery, and how full that is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Power {
    pub on_battery: bool,
    pub percent: Option<u32>,
}

/// Read from what the kernel says of each power supply. A desktop has no battery; a
/// mouse's or a controller's is not the device's own and is left out.
pub fn power(host: &dyn Host) -> Power {
    const SUPPLIES: &str = "/sys/class/power_supply"; // (not shown)
    let said = |name: &str, what: &str| first_line(host.read(&format!("{SUPPLIES}/{name}/{what}"))).unwrap_or_default();
    let supplies = host.list(SUPPLIES);
    let plugged = supplies.iter().any(|name| said(name, "type") != "Battery" && said(name, "online") == "1"); // (not shown)
    let own: Vec<&String> =
        supplies.iter().filter(|name| said(name, "type") == "Battery" && said(name, "scope") != "Device").collect(); // (not shown)
    let draining = own.iter().any(|name| said(name, "status") == "Discharging"); // (not shown)
    let percent = own.iter().filter_map(|name| said(name, "capacity").parse::<u32>().ok()).min();
    Power { on_battery: draining && !plugged, percent: percent.filter(|_| !own.is_empty()) }
}

/// Free room where `path` is, in megabytes, and whether `path` is a disk of its own
/// (not just a folder on a bigger one, which is measured as that one).
fn room_at(host: &dyn Host, path: &str) -> Option<(u64, bool)> {
    let out = host.run_briefly("df", &["-Pk", path], 10).ok()?;
    let fields: Vec<&str> = out.stdout.lines().nth(1)?.split_whitespace().collect();
    let free = fields.get(3)?.parse::<u64>().ok()? / 1024;
    Some((free, fields.last() == Some(&path)))
}

/// Look the device over before anything of the system is changed. An update cut off
/// half way can leave a computer that does not start, so one that looks likely to
/// be cut off is not begun: the battery is low, there is too little room for it to
/// finish, or another updater is at work on the same packages. `attended` is whether
/// a person asked for this update; with nobody there, running on the battery at all
/// is reason enough to wait.
///
/// What comes back is things worth saying before it starts ("running on battery").
/// Where something cannot be found out (no `df`, no battery to read), it is not a
/// reason to refuse. [The battery was read on a desktop with none, and from made-up
/// files; not on a laptop.]
pub fn preflight(host: &dyn Host, report: &Report, pending: &[Pending], attended: bool) -> Result<Vec<String>> {
    let wanted = |manager: Manager| {
        report.managers.contains(&manager) && (pending.is_empty() || pending.iter().any(|p| p.manager == manager))
    };
    let refuse = |why: String| Err(Error::Unsupported(why));
    // (A line, and the figures under it.)
    let told = |line: &str, rest: String, action| {
        Err(Error::from(crumpet_fetch::told::Told::new(line).detail(rest).action(action)))
    };
    let mut notes = Vec::new();
    let power = power(host);
    if power.on_battery {
        let percent = power.percent.unwrap_or(100);
        if !attended {
            return refuse(
                "Updates are not installed by themselves while this device runs on its battery.".to_string(),
            );
        }
        if percent < LOW_BATTERY {
            return told(
                "Plug this device in before updating.",
                format!(
                    "The battery is at {percent}%. An update cut off by an empty battery can leave the system unable to start."
                ),
                crumpet_fetch::told::Action::None,
            );
        }
        notes.push(format!(
            "This device is running on its battery ({percent}%). Keep it on until the update has finished."
        ));
    }
    let packages = [Manager::Pacman, Manager::Apt, Manager::Dnf, Manager::Zypper, Manager::RpmOstree];
    let system = packages.iter().any(|manager| wanted(*manager));
    // Crumpet OS writes its update to a part of the disk kept for it, which its own
    // command looks after, and its `/` is the image: read-only and always full. What
    // can run short is `/var`, where the apps are.
    let own = report.managers.contains(&Manager::CrumpetOs);
    if system || wanted(Manager::Flatpak) {
        // (`/var` and `/boot` only where they are disks of their own: as folders
        // they are the system's disk, already measured.)
        // On a system that is one image (Kinoite, Bazzite), `/` is the image itself,
        // read-only and always full (767 MB of 767 MB on Kinoite): its updates are
        // written beside it, on the disk at `/sysroot`.
        let root = if host.exists("/run/ostree-booted") { "/sysroot" } else { "/" }; // (not shown)
        let mut places = match own {
            true => Vec::new(),
            false => vec![(root, ROOM_FOR_SYSTEM, true)],
        };
        places.push(("/var", ROOM_FOR_SYSTEM, own));
        if system {
            places.push(("/boot", ROOM_FOR_BOOT, false));
        }
        for (path, least, always) in places {
            match room_at(host, path) {
                Some((free, own)) if (always || own) && free < least => {
                    // (Which disk, in words: "/ has 292 MB free" is no sentence, and a
                    // path in the middle of one cannot be put into another language.)
                    let rest = match path {
                        "/boot" => format!(
                            "The disk the system starts from has {free} MB free, and {least} MB is wanted to update safely."
                        ),
                        "/var" => format!(
                            "The disk that holds the system's own data has {free} MB free, and {least} MB is wanted to update safely."
                        ),
                        _ => format!("The system disk has {free} MB free, and {least} MB is wanted to update safely."),
                    };
                    // Snapper's snapshots keep what was deleted on the disk: the
                    // room a person freed stayed taken (C09). Said where it keeps them.
                    let rest = match snapshots_kept(host) {
                        true => format!("{rest} Snapshots of the system (snapper's) may be holding room too: deleting old ones in your snapshot tool frees it."),
                        false => rest,
                    };
                    return told("Free some room before updating.", rest, crumpet_fetch::told::Action::FreeRoom);
                }
                _ => {}
            }
        }
    }
    let busy = |names: &[&str]| names.iter().find(|name| running(host, name)).map(|name| name.to_string());
    let other = if wanted(Manager::Pacman) && host.exists(PACMAN_LOCK) {
        match pacman_at_work(host) {
            Some(name) => Some(name.to_string()),
            None => return refuse(Repair::PacmanLock.why().to_string()),
        }
    } else if wanted(Manager::Apt) {
        // unattended-upgrades' service runs all the time on Debian and Ubuntu, waiting
        // for a shutdown signal ("unattended-upgr" too): it is at work only while it
        // holds dpkg's or apt's lock. Counted as running, no update was ever begun.
        busy(&["apt", "apt-get", "dpkg", "aptitude"]).or_else(|| {
            (running(host, "unattended-upgr") && apt_lock_held(host)).then(|| "unattended-upgr".to_string())
        })
    } else if wanted(Manager::Dnf) {
        busy(&["dnf", "dnf5", "yum", "dnf-automatic"])
    } else if wanted(Manager::Zypper) {
        busy(&["zypper"])
    } else {
        None
    };
    if let Some(other) = other {
        return refuse(format!("Another updater is running ({other}). Wait for it to finish, then try again."));
    }
    Ok(notes)
}

/// Below this, in percent, an update is not begun on the battery.
const LOW_BATTERY: u32 = 30;
/// The least free room, in megabytes, for the system's packages to be replaced, and
/// for a new kernel beside the old one.
const ROOM_FOR_SYSTEM: u64 = 1024;
const ROOM_FOR_BOOT: u64 = 150;

/// `name old -> new`, as `checkupdates` and `pacman -Qu` print.
fn parse_pacman(text: &str) -> Vec<Pending> {
    let parse = |line: &str| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        match fields.as_slice() {
            // Packages the person told pacman to hold back are not coming.
            [.., "[ignored]"] => None,
            [name, from, "->", to, ..] => Some(Pending {
                name: name.to_string(),
                from: from.to_string(),
                to: to.to_string(),
                manager: Manager::Pacman,
                release: None,
            }),
            _ => None,
        }
    };
    text.lines().filter_map(parse).collect()
}

/// `Inst name [old] (new suite [arch])`, as `apt-get -s upgrade` prints.
fn parse_apt(text: &str) -> Vec<Pending> {
    let parse = |line: &str| {
        let rest = line.strip_prefix("Inst ")?;
        let name = rest.split_whitespace().next()?;
        let from = rest.split_once('[').and_then(|(_, r)| r.split_once(']')).map(|(v, _)| v).unwrap_or("");
        let to = rest.split_once('(')?.1.split_whitespace().next()?;
        // A brand-new dependency has no old version in brackets before the parenthesis.
        let from = if rest.find('[') < rest.find('(') { from } else { "" };
        Some(Pending {
            name: name.to_string(),
            from: from.to_string(),
            to: to.to_string(),
            manager: Manager::Apt,
            release: None,
        })
    };
    text.lines().filter_map(parse).collect()
}

/// apt asked what its update would do, without doing it.
const APT_SIMULATION: [&str; 5] = ["-s", "-o", "Debug::NoLocking=true", "--with-new-pkgs", "upgrade"]; // (not shown)

/// The packages apt's simulation says it keeps back: the names indented under
/// "The following packages have been kept back:" (or "...upgrades have been
/// deferred due to phasing:", Ubuntu's).
fn parse_apt_kept_back(text: &str) -> Vec<String> {
    let mut kept = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if !line.starts_with(' ') {
            let line = line.trim();
            inside = line.ends_with("kept back:") || line.ends_with("deferred due to phasing:"); // (not shown)
            continue;
        }
        if inside {
            kept.extend(line.split_whitespace().map(str::to_string));
        }
    }
    kept
}

/// `name.arch  version  repository`, as `dnf check-update` prints.
fn parse_dnf(text: &str) -> Vec<Pending> {
    let mut pending = Vec::new();
    for line in text.lines() {
        // What follows this heading is a list of replacements, not of updates.
        if line.starts_with("Obsoleting") {
            // (not shown)
            break;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if let [name, version, _repository] = fields.as_slice() {
            if let Some((name, _arch)) = name.rsplit_once('.') {
                let starts_with_digit = version.chars().next().is_some_and(|c| c.is_ascii_digit());
                if starts_with_digit {
                    pending.push(Pending {
                        name: name.to_string(),
                        from: String::new(),
                        to: version.to_string(),
                        manager: Manager::Dnf,
                        release: None,
                    });
                }
            }
        }
    }
    pending
}

/// What `zypper -x list-updates` prints: one `<update kind="package" name="…"
/// edition="new" edition-old="old" …>` for each. [Run against openSUSE Tumbleweed
/// 20261202 in a container.]
fn parse_zypper(text: &str) -> Vec<Pending> {
    let said = |tag: &str, key: &str| -> Option<String> {
        let rest = tag.split_once(&format!(" {key}=\""))?.1;
        Some(rest.split('"').next()?.replace("&amp;", "&"))
    };
    text.split("<update ")
        .skip(1)
        .filter_map(|rest| {
            // (With the space each attribute is looked for after.)
            let tag = format!(" {}", rest.split('>').next()?);
            let tag = tag.as_str();
            if said(tag, "kind").as_deref() != Some("package") {
                return None;
            }
            Some(Pending {
                name: said(tag, "name").filter(|name| !name.is_empty())?,
                from: said(tag, "edition-old").unwrap_or_default(),
                to: said(tag, "edition")?,
                manager: Manager::Zypper,
                release: None,
            })
        })
        .collect()
}

/// What `fwupdmgr get-updates --json` prints: each device with the releases newer than
/// what it has, newest first. [Run against fwupd's own test device, a pretend webcam.]
fn parse_fwupd(text: &str) -> Vec<Pending> {
    // (It may say a line or two before the JSON.)
    let Some(json) = text.find('{').map(|at| &text[at..]) else { return Vec::new() };
    let Ok(answer) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let devices = answer["Devices"].as_array().cloned().unwrap_or_default(); // (not shown)
    devices
        .iter()
        .filter_map(|device| {
            let newest = device["Releases"].as_array()?.first()?; // (not shown)
            Some(Pending {
                name: device["Name"].as_str().filter(|name| !name.trim().is_empty())?.trim().to_string(), // (not shown)
                from: device["Version"].as_str().unwrap_or_default().to_string(),
                to: newest["Version"].as_str()?.to_string(),
                manager: Manager::Firmware,
                release: None,
            })
        })
        .collect()
}

/// `application<TAB>version`, as `flatpak remote-ls --updates --columns=application,version` prints.
/// What `flatpak update` says it would do, read from the list it prints before asking
/// to go ahead: ` 1.\t\torg.example.App\tstable\tu\tflathub\t< 2 MB`. Only updates
/// (`u`) are counted; what would be installed alongside them is not something waiting.
fn parse_flatpak(text: &str) -> Vec<Pending> {
    let parse = |line: &str| {
        let fields: Vec<&str> = line.split('\t').map(str::trim).filter(|f| !f.is_empty()).collect();
        let numbered = fields.first()?.strip_suffix('.')?.chars().all(|c| c.is_ascii_digit());
        let name = *fields.get(1)?;
        let updating = fields.iter().skip(2).any(|f| *f == "u");
        (numbered && updating && name.contains('.') && !name.contains(' ')).then(|| Pending {
            name: name.to_string(),
            from: String::new(),
            to: String::new(),
            manager: Manager::Flatpak,
            release: None,
        })
    };
    text.lines().filter_map(parse).collect()
}

/// Asked without "yes to everything" and with nobody at a terminal, Flatpak lists what
/// an update would change and then answers its own question with "no". That list is
/// the truth about what is waiting. (`remote-ls --updates` is not: it also names apps
/// whose source merely describes them differently, such as the Fedora apps an Atomic
/// desktop comes with, which no update ever clears.) Once for this person's apps and
/// once for everyone's.
const FLATPAK_WAITING: [&[&str]; 2] = [&["update", "--user"], &["update", "--system"]];

/// What `rpm-ostree upgrade --check` says is available: one thing, the system itself.
fn parse_rpm_ostree(text: &str) -> Vec<Pending> {
    if !text.contains("AvailableUpdate") {
        return Vec::new();
    }
    let field = |name: &str| {
        text.lines()
            .skip_while(|line| !line.contains("AvailableUpdate"))
            .find_map(|line| line.trim().strip_prefix(name).map(|v| v.trim().to_string()))
    };
    // "41.20241112.0 (2024-11-12T01:02:03Z)": the version, without when it was built.
    let version = field("Version:").map(|v| v.split(" (").next().unwrap_or(&v).to_string()).unwrap_or_default();
    let what = field("Diff:").unwrap_or_default();
    vec![Pending {
        name: if what.is_empty() { "The system".to_string() } else { format!("The system ({what})") },
        from: String::new(),
        to: version,
        manager: Manager::RpmOstree,
        release: None,
    }]
}

/// Where Fedora lists what it has released, betas included and marked as such.
const FEDORA_RELEASES: &str = "https://fedoraproject.org/releases.json";

/// The newest finished release in Fedora's list for this flavour (all flavours when
/// `variant` is empty). "45 Beta" is not a number and so is not counted.
fn newest_fedora(list: &str, variant: &str) -> Option<u32> {
    let list: serde_json::Value = serde_json::from_str(list).ok()?;
    list.as_array()?
        .iter()
        .filter(|entry| {
            variant.is_empty() || entry["variant"].as_str().is_some_and(|v| v.eq_ignore_ascii_case(variant))
        })
        .filter_map(|entry| entry["version"].as_str()?.parse::<u32>().ok())
        .max()
}

/// Is there a whole new release of a Fedora image system, such as 45 for one on 44?
/// `rpm-ostree upgrade` never says so: it only follows the release already in use.
/// Only for systems that follow Fedora's own numbered images; one built by someone
/// else (which follows "stable" or "latest") moves on by itself.
fn newer_release(host: &dyn Host) -> Option<Pending> {
    if !host.has("curl") {
        return None;
    }
    let about = host.read("/etc/os-release").or_else(|| host.read("/usr/lib/os-release"))?;
    if os_release_value(&about, "ID")? != "fedora" {
        return None;
    }
    let now: u32 = os_release_value(&about, "VERSION_ID")?.parse().ok()?;
    let status: serde_json::Value =
        serde_json::from_str(&host.run("rpm-ostree", &["status", "--json"]).ok()?.stdout).ok()?;
    let booted = status["deployments"].as_array()?.iter().find(|d| d["booted"].as_bool() == Some(true))?;
    let from = booted["container-image-reference"].as_str().or_else(|| booted["origin"].as_str())?;
    let variant = os_release_value(&about, "VARIANT_ID").unwrap_or_default();
    let list = host.run("curl", &["-fsSL", "--max-time", "20", FEDORA_RELEASES]).ok().filter(|out| out.code == 0)?;
    let newest = newest_fedora(&list.stdout, &variant).filter(|newest| *newest > now)?;
    // "fedora:fedora/44/x86_64/kinoite", or "…quay.io/fedora/fedora-kinoite:44".
    let target = if from.contains(&format!("/{now}/")) {
        let target = from.replacen(&format!("/{now}/"), &format!("/{newest}/"), 1);
        // The place it comes from can say whether it has that one yet.
        if let (true, Some((remote, branch))) = (host.has("ostree"), target.split_once(':')) {
            if let Ok(out) = host.run("ostree", &["remote", "refs", remote]) {
                if out.code == 0 && !out.stdout.lines().any(|line| line.trim() == target || line.trim() == branch) {
                    return None;
                }
            }
        }
        target
    } else {
        format!("{}:{newest}", from.strip_suffix(&format!(":{now}"))?)
    };
    let name = match os_release_value(&about, "VARIANT") {
        Some(flavour) if !flavour.is_empty() => format!("Fedora {flavour} {newest}"),
        _ => format!("Fedora Linux {newest}"),
    };
    Some(Pending {
        name,
        from: now.to_string(),
        to: newest.to_string(),
        manager: Manager::RpmOstree,
        release: Some(target),
    })
}

/// Ubuntu's own answer to whether a newer release is out for this one (it follows the
/// person's choice of long-term releases only, or every one): `do-release-upgrade -c`
/// says "New release '24.04.5 LTS' available." Moving to it is left to Ubuntu's own
/// upgrader, which asks its questions as it goes. [Run in an Ubuntu 22.04 container.]
fn newer_ubuntu(host: &dyn Host, report: &Report) -> Option<String> {
    if !report.managers.contains(&Manager::Apt) || !host.has("do-release-upgrade") {
        return None;
    }
    // Ubuntu itself: on what is built from it (Mint, Pop!_OS) the tool would speak of
    // Ubuntu's releases, and their own upgraders are the way.
    let about = host.read("/etc/os-release").or_else(|| host.read("/usr/lib/os-release"))?;
    if os_release_value(&about, "ID")? != "ubuntu" {
        return None;
    }
    // It asks Ubuntu's servers. Not long: the list of updates waits for this answer,
    // and on a network that answers nothing it must not wait minutes.
    let out = host.run_briefly("do-release-upgrade", &["-c"], 20).ok()?;
    let said = out.stdout.lines().find_map(|line| line.trim().strip_prefix("New release '"))?; // (not shown)
    let name = said.split('\'').next()?.trim();
    // (A name, not whatever else a line might hold.)
    let plain =
        !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_alphanumeric() || " .-".contains(c));
    plain.then(|| name.to_string())
}

/// Is a whole-image system in the middle of changing itself? Its updater works on
/// after the program that asked has gone, and says so when asked how things stand.
pub fn image_changing(host: &dyn Host) -> bool {
    if let Some(status) = crumpet_os::status(host) {
        return status.busy;
    }
    if !host.has("rpm-ostree") || !host.exists("/run/ostree-booted") {
        return false;
    }
    let Ok(out) = host.run("rpm-ostree", &["status", "--json"]) else { return false };
    serde_json::from_str::<serde_json::Value>(&out.stdout)
        .is_ok_and(|status| status.get("transaction").is_some_and(|t| !t.is_null()))
}

/// The image kept from before this one, to go back to: the one listed after the
/// running image, where the running one is also the one the next start takes and
/// nothing is waiting. By its version, else its checksum.
fn previous_image(host: &dyn Host) -> Option<String> {
    if let Some(status) = crumpet_os::status(host) {
        // (By its whole name: a bare "1" means little in a sentence.)
        let before = status.previous.filter(|_| status.waiting.is_none())?;
        return Some(format!("{} {before}", Manager::CrumpetOs.label()));
    }
    if !host.has("rpm-ostree") || !host.exists("/run/ostree-booted") || image_staged(host) {
        return None;
    }
    let out = host.run("rpm-ostree", &["status", "--json"]).ok()?;
    let status = serde_json::from_str::<serde_json::Value>(&out.stdout).ok()?;
    let all = status["deployments"].as_array()?; // (not shown)
    if all.first()?["booted"].as_bool() != Some(true) {
        return None;
    }
    let before = all.get(1)?;
    ["version", "checksum"].iter().find_map(|key| before[*key].as_str()).map(str::to_string)
    // (not shown)
}

/// On a whole-image system: the packages layered onto the image (`rpm-ostree
/// install`), which are all that can be taken off it. Empty elsewhere, or where it
/// cannot be told. Read from the image the next start takes (the first in rpm-ostree's
/// list), not the running one: a package added with `--apply-live` is in use already
/// and had no Uninstall until a restart, and one taken off kept its Uninstall.
pub fn layered_packages(host: &dyn Host) -> Vec<String> {
    if !host.has("rpm-ostree") || !host.exists("/run/ostree-booted") {
        return Vec::new();
    }
    let Ok(out) = host.run("rpm-ostree", &["status", "--json"]) else { return Vec::new() };
    let Ok(status) = serde_json::from_str::<serde_json::Value>(&out.stdout) else { return Vec::new() };
    let Some(next) = status["deployments"].as_array().and_then(|all| all.first()) else { return Vec::new() };
    ["requested-packages", "requested-local-packages"] // (not shown)
        .iter()
        .flat_map(|key| next[*key].as_array().cloned().unwrap_or_default())
        .filter_map(|name| name.as_str().map(str::to_string))
        .collect()
}

/// Go back to the image before this one, from the next start: `rpm-ostree rollback`,
/// which asks for the password itself where the system wants one. What it says
/// goes to `line`. [Command as rpm-ostree documents it; run only against stand-ins.]
/// On Crumpet OS, the same through its own command.
pub fn roll_back(host: &dyn Host, line: &mut dyn FnMut(&str)) -> Result<()> {
    if host.has(crumpet_os::COMMAND) {
        return run_updater(host, Manager::CrumpetOs, crumpet_os::COMMAND, &["rollback"], line);
    }
    run_updater(host, Manager::RpmOstree, "rpm-ostree", &["rollback"], line)
}

/// Change what Crumpet OS is made of (see [`Changes`]): a version with the change is made
/// beside the running one, and takes over at the next start. What is said on the way,
/// how far it is among it ("45%"), goes to `line`.
pub fn change_system(host: &dyn Host, change: &Change, line: &mut dyn FnMut(&str)) -> Result<()> {
    crumpet_os::change(host, change, line)
}

/// Has a newer image been fetched that takes over at the next start? Then the first
/// of the system's images is not the one that is running.
fn image_staged(host: &dyn Host) -> bool {
    if let Some(status) = crumpet_os::status(host) {
        return status.waiting.is_some();
    }
    images(host).is_some_and(|(waiting, _)| waiting.is_some())
}

/// Is the image waiting for the next start older than the running one, by their
/// versions ("45.20261201.0" before "45.20261220.0")? Then the restart goes back
/// (a rollback, or an older image put there by hand), and is said as that.
fn staged_is_older(host: &dyn Host) -> bool {
    if let Some(status) = crumpet_os::status(host) {
        return status.goes_back();
    }
    let Ok(out) = host.run("rpm-ostree", &["status", "--json"]) else { return false };
    let Ok(status) = serde_json::from_str::<serde_json::Value>(&out.stdout) else { return false };
    let all = status["deployments"].as_array().cloned().unwrap_or_default(); // (not shown)
    let version = |image: &serde_json::Value| image["version"].as_str().map(str::to_string); // (not shown)
    let is = |image: &serde_json::Value, what: &str| image[what].as_bool() == Some(true);
    let waiting =
        all.iter().find(|image| is(image, "staged")).or_else(|| all.first().filter(|first| !is(first, "booted"))); // (not shown)
    let booted = all.iter().find(|image| is(image, "booted")); // (not shown)
    match (waiting.and_then(version), booted.and_then(version)) {
        (Some(waiting), Some(booted)) => crumpet_fetch::version::compare_rpm(&waiting, &booted).is_lt(),
        _ => false,
    }
}

/// A whole-image system's images, by their checksums: the one waiting to take over
/// at the next start, if there is one, and the one that is running. Waiting is the
/// one the system itself calls staged; where it does not say, the first of its
/// images when that is not the running one.
fn images(host: &dyn Host) -> Option<(Option<String>, Option<String>)> {
    if !host.has("rpm-ostree") || !host.exists("/run/ostree-booted") {
        return None;
    }
    let out = host.run("rpm-ostree", &["status", "--json"]).ok()?;
    let status = serde_json::from_str::<serde_json::Value>(&out.stdout).ok()?;
    let all = status["deployments"].as_array()?; // (not shown)
                                                 // (An image with no checksum to its name still counts, by its version.)
    let name = |image: &serde_json::Value| {
        ["checksum", "id", "version"] // (not shown)
            .iter()
            .find_map(|key| image[*key].as_str())
            .unwrap_or_default()
            .to_string()
    };
    let is = |image: &serde_json::Value, what: &str| image[what].as_bool() == Some(true);
    let waiting = all
        .iter()
        .find(|image| is(image, "staged")) // (not shown)
        .or_else(|| all.first().filter(|first| first["booted"].as_bool() == Some(false))); // (not shown)
    let booted = all.iter().find(|image| is(image, "booted")); // (not shown)
    Some((waiting.map(name), booted.map(name)))
}

/// A system that follows a container image: is the image published under the name
/// it follows (`ghcr.io/ublue-os/bazzite:stable`) another than the one running, by
/// its digest? Asked of the registry with `skopeo inspect`, which needs no password.
/// None where that cannot be told (no skopeo, no digest kept, no answer).
/// [The fields as rpm-ostree 2025 writes them and skopeo's --format; tried only with
/// made-up answers.]
fn newer_image_by_digest(host: &dyn Host) -> Option<Pending> {
    if !host.has("skopeo") {
        return None;
    }
    let out = host.run("rpm-ostree", &["status", "--json"]).ok()?;
    let status = serde_json::from_str::<serde_json::Value>(&out.stdout).ok()?;
    let booted = status["deployments"].as_array()?.iter().find(|image| image["booted"].as_bool() == Some(true))?;
    let reference = booted["container-image-reference"].as_str()?; // (not shown)
    let running = booted["container-image-reference-digest"].as_str()?; // (not shown)
                                                                        // "ostree-image-signed:docker://ghcr.io/..." or "ostree-unverified-registry:ghcr.io/...":
                                                                        // the registry's address, as skopeo takes it.
    let image = reference
        .rsplit_once("docker://")
        .map(|(_, image)| image)
        .or_else(|| reference.split_once(':').map(|(_, image)| image))?;
    let plain = !image.is_empty()
        && !image.starts_with('-')
        && image.chars().all(|c| c.is_ascii_alphanumeric() || "./:-_@".contains(c));
    if !plain {
        return None;
    }
    let address = format!("docker://{image}");
    let said = host.run("skopeo", &["inspect", "--no-tags", "--format", "{{.Digest}}", &address]).ok()?; // (not shown)
    let published = said.stdout.trim();
    (said.code == 0 && published.starts_with("sha256:") && published != running).then(|| Pending {
        name: "The system (a newer image)".to_string(),
        from: booted["version"].as_str().unwrap_or_default().to_string(),
        to: published.chars().take(19).collect(),
        manager: Manager::RpmOstree,
        release: None,
    })
}

/// On a whole-image system: was the device restarted, and the image that was waiting
/// did not take over? Asking for a restart again would go round for good (as it did
/// on a Fedora Kinoite box, four restarts running), so it is said instead, with the
/// system's own reason where it kept one.
///
/// What was waiting, and during which run of the system, is kept in a small file in
/// `notes`. The same image still waiting in a later run did not take; so did one
/// that is gone and not running, once it has failed before. [Worked through with
/// made-up answers from `rpm-ostree status`; no system whose restart fails was at
/// hand.]
fn restart_that_did_not_take(host: &dyn Host, notes: &std::path::Path) -> Option<String> {
    let (waiting, booted) = images(host)?;
    let booted = booted.unwrap_or_default();
    let run = first_line(host.read("/proc/sys/kernel/random/boot_id"))?;
    let path = notes.join("restart-waiting"); // (not shown)
                                              // Kept: the run of the system it was written in, the image that was waiting,
                                              // the image that was running then, and how things stood ("waiting", "failed",
                                              // or "dropped" once the system has let go of an image that failed).
    let noted = std::fs::read_to_string(&path).ok().and_then(|text| {
        let mut lines = text.lines().map(str::to_string);
        Some((lines.next()?, lines.next()?, lines.next()?, lines.next()?))
    });
    let note = |image: &str, stands: &str| {
        let _ = std::fs::create_dir_all(notes);
        let _ = std::fs::write(&path, format!("{run}\n{image}\n{booted}\n{stands}\n"));
    };
    let forget = || {
        let _ = std::fs::remove_file(&path);
    };
    let failed = match (waiting, noted) {
        (Some(image), Some((then, was, _, stood))) if was == image => match stood.as_str() {
            // Put in place again after it failed: a new try, not yet a failure.
            "dropped" => {
                note(&image, "waiting"); // (not shown)
                false
            }
            "failed" => true, // (not shown)
            // It was waiting before this run of the system began, and still is.
            _ if then != run => {
                note(&image, "failed"); // (not shown)
                true
            }
            _ => false,
        },
        (Some(image), _) => {
            note(&image, "waiting"); // (not shown)
            false
        }
        (None, Some((then, was, running_then, stood))) => {
            if booted == was || (then != run && booted != running_then) {
                // It took over; or the system has moved on some other way.
                forget();
                false
            } else if stood != "waiting" || then != run {
                // The system restarted into the image it was running before, and
                // has let go of the one that should have taken over.
                note(&was, "dropped"); // (not shown)
                true
            } else {
                false
            }
        }
        (None, None) => false,
    };
    failed.then(|| {
        // What the step that puts the image in place at shutdown said last time.
        let args =
            ["-b", "-1", "-u", "ostree-finalize-staged.service", "-p", "err", "-o", "cat", "--no-pager", "-n", "5"];
        host.run_briefly("journalctl", &args, 10)
            .ok()
            .and_then(|out| out.stdout.lines().rev().find(|line| !line.trim().is_empty()).map(str::to_string))
            .map(|line| line.trim().chars().take(240).collect())
            .unwrap_or_default()
    })
}

/// [`check`], and on a whole-image system whether its last restart took the waiting
/// image in (see `Check::restart_failed`), remembered between runs in `notes`.
pub fn check_at(host: &dyn Host, report: &Report, notes: &std::path::Path) -> Check {
    let mut check = check(host, report);
    if report.managers.contains(&Manager::RpmOstree) {
        check.restart_failed = restart_that_did_not_take(host, notes);
    }
    check
}

/// A tool that could not say what it would update, in words.
fn unchecked(tool: &str, out: &Output) -> Error {
    known_failure(tool, &format!("{}\n{}", out.stdout, out.stderr)).unwrap_or_else(|| {
        Error::Unsupported(format!("{tool} could not check for updates (it ended with code {}).", out.code))
    })
}

/// What apt would update, from what its simulation said.
fn apt_pending(said: Output) -> Result<Vec<Pending>> {
    if said.code != 0 {
        return Err(unchecked("apt", &said));
    }
    Ok(parse_apt(&said.stdout))
}

fn pending_for(host: &dyn Host, manager: Manager) -> Result<Vec<Pending>> {
    match manager {
        Manager::Pacman if host.has("checkupdates") => {
            // 0: updates listed. 2: none. Anything else: it could not check.
            let out = host.run("checkupdates", &[])?;
            match out.code {
                0 | 2 => Ok(parse_pacman(&out.stdout)),
                _ => Err(unchecked("checkupdates", &out)),
            }
        }
        // Without it, what it does: fresh lists fetched into a copy of pacman's
        // database of its own, never into the system's (that would be a partial
        // upgrade waiting to happen), and read against what is installed.
        Manager::Pacman if host.has("fakeroot") => {
            let out = host.run("sh", &["-c", PACMAN_FRESH_LISTS])?;
            match out.code {
                // (pacman -Qu ends with 1 when nothing is newer.)
                0 | 1 => Ok(parse_pacman(&out.stdout)),
                _ => Err(Error::Unsupported(PACMAN_UNCHECKED.to_string())),
            }
        }
        // Neither: the package lists already on disk, which may be weeks old, are all
        // there is. What they show is shown, with their age; "up to date" is never
        // said from them.
        Manager::Pacman => {
            let found = parse_pacman(&host.run("pacman", &["-Qu"])?.stdout);
            match found.is_empty() {
                true => Err(Error::Unsupported(PACMAN_UNCHECKED.to_string())),
                false => Ok(found),
            }
        }
        Manager::Apt => {
            // As the install runs it (`--with-new-pkgs`): an update that brings a new
            // package along, as a new kernel does, is not held back and left unsaid.
            apt_pending(host.run("apt-get", &APT_SIMULATION)?)
        }
        Manager::Dnf => {
            // 100: updates listed. 0: none.
            let out = host.run("dnf", &["-q", "check-update"])?;
            match out.code {
                0 | 100 => Ok(parse_dnf(&out.stdout)),
                _ => Err(unchecked("dnf", &out)),
            }
        }
        Manager::Zypper => {
            // From the lists already on disk (refreshing them needs a password; the
            // system's own timer does it). As XML, which says both versions.
            let out = host.run("zypper", &["--non-interactive", "--no-refresh", "-x", "list-updates"])?;
            match out.code {
                0 => Ok(parse_zypper(&out.stdout)),
                _ => Err(unchecked("zypper", &out)),
            }
        }
        Manager::Apk => {
            // From the lists already on disk, as the person: what is installed older
            // than what the lists offer ("htop-3.4.0-r0   <   3.4.1-r1").
            // [apk's output as its manual shows it; not yet read on a real Alpine.]
            let out = host.run("apk", &["version", "-l", "<"])?;
            match out.code {
                0 => Ok(parse_apk_version(&out.stdout)),
                _ => Err(unchecked("apk", &out)),
            }
        }
        Manager::RpmOstree => {
            // A newer image already fetched and waiting for a restart is not waiting
            // to be installed again.
            // Nor is anything while it is busy installing: it would only answer that
            // it is busy.
            if image_staged(host) || image_changing(host) {
                return Ok(Vec::new());
            }
            // A whole new release takes the place of an update to this one: moving
            // to it brings everything up to date.
            if let Some(release) = newer_release(host) {
                return Ok(vec![release]);
            }
            // 0: a newer image is described. 77: there is none.
            let out = host.run("rpm-ostree", &["upgrade", "--check"])?;
            let none = out.code == 77 || out.stdout.contains("No updates") || out.stdout.contains("No upgrade"); // (not shown)
            match out.code {
                0 if !none => Ok(parse_rpm_ostree(&out.stdout)),
                // A system that follows a container image (Bazzite, Bluefin): its
                // check said nothing was new while one two weeks newer was published.
                // The image's own digest where it is published is the answer.
                _ if none => Ok(newer_image_by_digest(host).into_iter().collect()),
                _ => Err(unchecked("rpm-ostree", &out)),
            }
        }
        Manager::CrumpetOs => crumpet_os::pending(host),
        Manager::Firmware => {
            // From the list fwupd keeps itself (its own timer refreshes it). 0: updates
            // listed. 2: nothing to do. Never asks anything.
            let out = host.run("fwupdmgr", &["get-updates", "--json", "--no-unreported-check"])?;
            // (Anything else: fwupd cannot work here, in a container or with no
            // devices it knows. That is nothing waiting, not a check that failed.)
            match out.code {
                0 | 2 => Ok(parse_fwupd(&out.stdout)),
                _ => Ok(Vec::new()),
            }
        }
        Manager::Flatpak => {
            let mut pending: Vec<Pending> = Vec::new();
            let mut answered = false;
            let mut last = None;
            for args in FLATPAK_WAITING {
                let out = host.run("flatpak", args)?;
                let found = parse_flatpak(&out.stdout);
                // It ends with 0 when nothing is waiting and with 1 when it listed
                // what is and then declined its own question.
                if out.code == 0 || !found.is_empty() {
                    answered = true;
                    for found in found {
                        // The same app can be there for everyone and for this person.
                        if !pending.iter().any(|p| p.name == found.name) {
                            pending.push(found);
                        }
                    }
                } else {
                    last = Some(out);
                }
            }
            // One of the two not answering (no apps of that kind, say) is not a failure.
            match (answered, last) {
                (false, Some(out)) => Err(unchecked("Flatpak", &out)),
                _ => Ok(pending),
            }
        }
    }
}

/// What `checkupdates` (pacman-contrib) does, for where it is not installed: the
/// package lists fetched afresh into a database of this person's own beside the
/// system's, with the system's record of what is installed linked in, and what is
/// newer printed. Ends with 3 where the lists could not be fetched. Fixed text.
/// In the person's own cache folder, never the shared temporary one, where somebody
/// else on the computer could have made it first and chosen what the check finds.
/// [Learnt from checkupdates' own script; run here only against stand-ins.]
const PACMAN_FRESH_LISTS: &str = "db=\"${XDG_CACHE_HOME:-${HOME:?}/.cache}/crumpet-checkup-db\"; \
    umask 077; mkdir -p \"$db\" && ln -sfn /var/lib/pacman/local \"$db/local\" || exit 3; \
    { fakeroot -- pacman -Sy --disable-sandbox --dbpath \"$db\" --logfile /dev/null >/dev/null 2>&1 || \
      fakeroot -- pacman -Sy --dbpath \"$db\" --logfile /dev/null >/dev/null 2>&1; } || exit 3; \
    exec pacman -Qu --dbpath \"$db\""; // (not shown)

/// apt has never fetched its lists of packages here.
pub const APT_NO_LISTS: &str = "The list of updates has not been fetched yet. Check again fetches it.";

/// pacman's updates could not be looked for: neither `checkupdates` nor `fakeroot`
/// is here to fetch fresh lists without a password, or fetching them failed. An update
/// fetches them itself, with the password, and needs neither.
const PACMAN_UNCHECKED: &str =
    "The list of updates could not be fetched. Update system fetches it and installs what is new.";

/// Does `fwupdmgr get-devices --json` list a device whose new firmware is written
/// and takes effect at the next restart or power-off? Its `UpdateState`, as a word
/// or as the number older versions print.
fn firmware_waits(text: &str) -> bool {
    let Some(json) = text.find('{').map(|at| &text[at..]) else { return false };
    let Ok(answer) = serde_json::from_str::<serde_json::Value>(json) else { return false };
    let devices = answer["Devices"].as_array().cloned().unwrap_or_default(); // (not shown)
    devices.iter().any(|device| {
        let state = &device["UpdateState"]; // (not shown)
        matches!(state.as_str(), Some("needs-reboot" | "needs-shutdown")) || state.as_u64() == Some(4)
    })
}

/// A kernel's modules folder that holds only the indexes depmod writes beside the
/// modules (modules.dep, modules.alias...), and nothing of the kernel itself: no
/// `kernel` folder, no `modules.builtin` or `modules.order`, which come with the
/// kernel. Once pacman has taken a kernel's files away, its folder can stay behind
/// like this, its files no package's. [Seen on Arch, retest 4: the running
/// 7.3.6-arch1-2's folder kept 11 such files after the update to 7.3.9, and Crumpet
/// Market said "Up to date" where a restart was owed.]
fn only_indexes_left(names: &[String]) -> bool {
    !names.is_empty()
        && names.iter().all(|name| {
            name.starts_with("modules.")
                && !matches!(name.as_str(), "modules.builtin" | "modules.builtin.modinfo" | "modules.order")
        })
}

/// Is the running kernel one that has since been replaced or removed?
fn restart_needed(host: &dyn Host) -> bool {
    // A whole-image system: a newer image is in place and waiting.
    if image_staged(host) {
        return true;
    }
    // Debian and Ubuntu leave a note; so does zypper.
    if host.exists("/var/run/reboot-required")
        || host.exists("/run/reboot-required")
        || host.exists("/run/reboot-needed")
    {
        return true;
    }
    // Firmware written but not yet in use: fwupd says so in the device's update
    // state. (Not in its flags: `needs-reboot` there says what kind of device it is,
    // one whose firmware always takes a restart, and most computers have such a
    // device. Read as something waiting, it asked for a restart at every check, for
    // good, on a Fedora Kinoite box.) [The state was read off fwupd's own header;
    // no device with firmware waiting was at hand.]
    if host.has("fwupdmgr") {
        let waits = host
            .run("fwupdmgr", &["get-devices", "--json", "--no-unreported-check"])
            .is_ok_and(|out| out.code == 0 && firmware_waits(&out.stdout));
        if waits {
            return true;
        }
    }
    // Inside a container the kernel is the host's, and never has its files here.
    // And a whole-image system says what waits by its images, above: its kernel's
    // files are where the running image has them.
    if host.exists("/run/.containerenv") || host.exists("/.dockerenv") || host.exists("/run/ostree-booted") {
        return false;
    }
    // Elsewhere: the running kernel's own files are gone once a newer one replaced it.
    // (Its folder can stay behind holding only what depmod wrote there, none of it the
    // kernel's own: gone all the same.)
    let Some(kernel) = first_line(host.read("/proc/sys/kernel/osrelease")) else { return false };
    let folder = format!("/usr/lib/modules/{kernel}");
    if host.exists("/usr/lib/modules") && (!host.exists(&folder) || only_indexes_left(&host.list(&folder))) {
        return true;
    }
    // Fedora keeps the old kernels beside the new one, and starts the newest: a newer
    // one installed than the one running waits for a restart. (Only of the same
    // kind: "6.11.6-300.fc41.x86_64" beside "6.11.5-300.fc41.x86_64".)
    // [The names as Fedora's kernels are installed; tried only with made-up folders.]
    if host.exists("/etc/fedora-release") && newer_kernel_installed(&kernel, &host.list("/usr/lib/modules")) {
        return true;
    }
    // Debian, Ubuntu and Mint keep the kernel that is running too, and start the
    // newest: Mint leaves no reboot-required note and has no needrestart, so a newer
    // kernel there in /boot is what says a restart waits. (Of the same flavour:
    // "7.0.0-44-generic" over "6.14.0-37-generic", "6.12.122+deb13-amd64" over
    // "6.12.117+deb13-amd64".) [The names as seen on Mint 22.3 and Debian 13; tried
    // only with made-up files.]
    host.exists("/var/lib/dpkg/status") && newer_deb_kernel_installed(&kernel, &host.list("/boot"))
}

/// Is one of `/boot`'s kernels (`vmlinuz-<release>`) a newer one of the same flavour
/// as `running`, by Debian's way of comparing versions?
fn newer_deb_kernel_installed(running: &str, boot: &[String]) -> bool {
    // "7.0.0-44-generic": its version ("7.0.0-44") and flavour ("generic").
    let split = |release: &str| -> Option<(String, String)> {
        let (version, flavour) = release.rsplit_once('-')?;
        let flavour_only = !flavour.is_empty() && flavour.chars().all(|c| c.is_ascii_alphanumeric());
        flavour_only.then(|| (version.to_string(), flavour.to_string()))
    };
    let Some((mine, flavour)) = split(running) else { return false };
    boot.iter()
        .filter_map(|name| name.strip_prefix("vmlinuz-"))
        .filter_map(split)
        .any(|(version, other)| other == flavour && crumpet_fetch::version::compare_deb(&version, &mine).is_gt())
}

/// Is one of `installed` (kernel releases, as `/usr/lib/modules` names them) a newer
/// one of the same build as `running`?
fn newer_kernel_installed(running: &str, installed: &[String]) -> bool {
    // "6.11.5-300.fc41.x86_64": its version, and what it is built as (".fc41.x86_64").
    let split = |release: &str| -> Option<(String, String)> {
        let (version, rest) = release.split_once('-')?;
        let build = rest.split_once('.').map(|(_, build)| build).unwrap_or_default();
        let number = rest.split('.').next().unwrap_or_default();
        Some((format!("{version}-{number}"), build.to_string()))
    };
    let Some((mine, build)) = split(running) else { return false };
    installed.iter().filter_map(|release| split(release)).any(|(version, other)| {
        other == build && crumpet_fetch::version::compare_rpm(&version, &mine) == std::cmp::Ordering::Greater
    })
}

/// Look for updates. Never asks for a password and never changes the system.
pub fn check(host: &dyn Host, report: &Report) -> Check {
    let mut check = Check::default();
    let mut apt_said: Option<Option<Output>> = None;
    for manager in &report.managers {
        // Another updater at work on it right now (begun before Crumpet Market was
        // opened, or by the system's own timer): it is being installed, and asking
        // the tool now would only wait behind it. ("Checking for updates…" for as
        // long as someone else's dnf ran, on Fedora.)
        if updating_now(host, *manager) {
            check.installing = true;
            continue;
        }
        // (apt's is asked once and read twice: what it would update, and what it keeps
        // back. A run takes a second or two.)
        let found = match manager {
            Manager::Apt => {
                let said = host.run("apt-get", &APT_SIMULATION);
                apt_said = Some(said.as_ref().ok().cloned());
                said.and_then(apt_pending)
            }
            _ => pending_for(host, *manager),
        };
        match found {
            Ok(found) => check.pending.extend(found),
            Err(e) => check.problems.push(e.to_string()),
        }
    }
    check.restart_needed = restart_needed(host);
    if report.facts.iter().any(|fact| fact.name == "Storage") {
        check.storage = storage_now(host);
    }
    if report.managers.contains(&Manager::Pacman) {
        check.way_back = way_back(host);
        check.started_from = started_from_fallback(host);
        // Another program is changing the packages: a kernel's files may be away for a
        // moment. No restart is offered in the middle of it, and nothing is said of a
        // kernel that does not start; the next check, once it is done, says what is so.
        if pacman_at_work(host).is_some() {
            check.restart_needed = false;
            check.started_from = None;
        } else if let Ok(out) = host.run_briefly("pacman", &["-Qu"], 30) {
            // What is held back, said: from pacman's own lists, as `checkupdates` leaves
            // these out without a word.
            check.held = pacman_held(host, &out.stdout);
            let held = &check.held;
            check.pending.retain(|p| p.manager != Manager::Pacman || !held.contains(&p.name));
        }
    }
    check.goes_back = check.restart_needed && staged_is_older(host);
    check.repair = repair_wanted(host, report, &check.problems);
    // Never "Restart to finish updating" while a kernel's files are missing: the
    // restart would start a computer with no kernel or no start-up image (A15-A20).
    if check.repair == Some(Repair::ArchKernels) {
        check.restart_needed = false;
        check.goes_back = false;
    }
    check.newer_release = newer_ubuntu(host, report);
    let image = report.managers.iter().any(|m| matches!(m, Manager::RpmOstree | Manager::CrumpetOs));
    check.installing |= image && image_changing(host);
    if image && !check.installing {
        check.rollback = previous_image(host);
    }
    if report.managers.contains(&Manager::CrumpetOs) {
        let status = crumpet_os::status(host);
        check.restart_failed = status.as_ref().and_then(|status| status.did_not_start());
        check.changes = status.and_then(|status| status.changes());
    }
    if report.managers.contains(&Manager::Pacman) {
        check.pacnew = pacnew_files(host);
    }
    if report.managers.contains(&Manager::Apt) {
        // (Not asked above while another updater is at work: what is held is still said.)
        let said = apt_said.unwrap_or_else(|| host.run("apt-get", &APT_SIMULATION).ok()).filter(|out| out.code == 0);
        let mut held = said.map(|out| parse_apt_kept_back(&out.stdout)).unwrap_or_default();
        // Mint: what the person told its Update Manager to ignore is not installed
        // here either, and is said as held back.
        let ignored = mint_ignored(host);
        check.pending.retain(|p| {
            let skip = p.manager == Manager::Apt && ignores(&ignored, &p.name, &p.to);
            if skip {
                held.push(p.name.clone());
            }
            !skip
        });
        // What is held on purpose, even where nothing newer has come for it yet, is
        // not news; only what is held and waiting is.
        held.sort();
        held.dedup();
        check.held = held;
    }
    // apt with no lists at all (a fresh image), or none for a source it reads (Mint's
    // template), knows of nothing newer, which is no "up to date": said, and Check
    // again fetches them (an age of 0, older than any).
    let no_apt_lists = report.managers.contains(&Manager::Apt)
        && host.exists("/var/lib/apt/lists")
        && !host
            .list("/var/lib/apt/lists")
            .iter()
            .any(|file| file.ends_with("_Packages") || file.contains("_Packages."))
        || report.managers.contains(&Manager::Apt) && apt_sources::unfetched(host);
    // apk's lists, fetched into its cache by `apk update`: none there on a fresh
    // postmarketOS. [Seen on postmarketOS v26.06.]
    let no_apk_lists = report.managers.contains(&Manager::Apk)
        && !host.list("/var/cache/apk").iter().any(|file| file.starts_with("APKINDEX.") && file.ends_with(".tar.gz"));
    if no_apt_lists || no_apk_lists {
        check.problems.push(APT_NO_LISTS.to_string());
    }
    check.lists_fetched = if no_apt_lists || no_apk_lists {
        Some(0)
    } else if report.managers.contains(&Manager::Apt) {
        host.modified("/var/lib/apt/periodic/update-success-stamp").or_else(|| host.modified("/var/lib/apt/lists"))
    } else if report.managers.contains(&Manager::Pacman) && !host.has("checkupdates") && !host.has("fakeroot") {
        host.modified("/var/lib/pacman/sync")
    } else if report.managers.contains(&Manager::Zypper) {
        zypper_lists_fetched(host)
    } else if report.managers.contains(&Manager::Apk) {
        // (A list keeps the time it was published at; the folder's is when one last came,
        // and `apk update` through here marks it also when none was newer.)
        const LISTS: &str = "/var/cache/apk"; // (not shown)
        let lists = host.list(LISTS).into_iter().filter(|file| file.starts_with("APKINDEX."));
        newest(host, &mut lists.map(|file| format!("{LISTS}/{file}")).chain([LISTS.to_string()]))
    } else {
        None
    };
    if check.lists_fetched == Some(0) && !check.problems.iter().any(|problem| problem == APT_NO_LISTS) {
        check.problems.push(APT_NO_LISTS.to_string());
    }
    check
}

/// The latest time any of these files was written.
fn newest(host: &dyn Host, files: &mut dyn Iterator<Item = String>) -> Option<u64> {
    files.filter_map(|file| host.modified(&file)).max()
}

/// When zypper's lists were last fetched: the check reads the ones on disk, and where
/// nothing fetches them by itself (PackageKit does, where it is installed), "up to date"
/// could be weeks old. zypper marks each source's own index at every refresh, also
/// when nothing was new. 0 where there is a place for them and none in it.
/// [Seen in Tumbleweed's image, with a source on the same computer.]
fn zypper_lists_fetched(host: &dyn Host) -> Option<u64> {
    const RAW: &str = "/var/cache/zypp/raw"; // (not shown)
    if !host.exists(RAW) {
        return None;
    }
    let sources = host.list(RAW);
    let mut files = sources.iter().map(|source| format!("{RAW}/{source}/repodata/repomd.xml")); // (not shown)
                                                                                                // (Something there, but not of that kind: its age is not known.)
    newest(host, &mut files).or(if sources.is_empty() { Some(0) } else { None })
}

/// The commands that install everything waiting, in order. Those that change the system
/// run through `pkexec`, which shows the desktop's own password prompt.
/// [pacman's was run for real through the app on Arch: 106 packages, a new kernel
/// among them. zypper's "dist-upgrade" was run for real in a Tumbleweed container, with
/// one update waiting. apt's and dnf's have not been run on a real system.]
pub fn update_commands(report: &Report) -> Vec<(Manager, &'static str, Vec<&'static str>)> {
    // One command, so one password prompt. The text is fixed; nothing is spliced into it.
    // (Another apt at work for a moment, as its own timer's is each day, is waited
    // for, for two minutes, where apt would otherwise stop at once.)
    // (After an upgrade that failed, apt's downloads are cleared: on a full disk
    // the 84 MB it left there were the room the person needed, and nothing said so.)
    // (`umask 022` in each: files root writes as it updates are readable by the
    // person, whose own checks read them. Under a umask of 077 dnf's state files
    // came out 0600, and every later check by the person failed with "code 1".)
    const APT: &str =
        "umask 022; apt-get -o DPkg::Lock::Timeout=120 update && DEBIAN_FRONTEND=noninteractive apt-get -y \
                       -o DPkg::Lock::Timeout=120 -o Dpkg::Options::=--force-confold --with-new-pkgs upgrade; \
                       code=$?; [ $code -eq 0 ] || apt-get clean; exit $code";
    const DNF: &str = "umask 022; exec dnf -y upgrade --refresh"; // (not shown)
                                                                  // (Fresh lists first, then everything; never a question, which nobody sees.)
    const APK: &str = "umask 022; apk update && touch /var/cache/apk && exec apk upgrade --no-interactive"; // (not shown)
    let command = |manager: &Manager| match manager {
        Manager::Pacman => (*manager, "pkexec", vec!["sh", "-c", PACMAN_UPDATE]),
        Manager::Apt => (*manager, "pkexec", vec!["sh", "-c", APT]),
        Manager::Dnf => (*manager, "pkexec", vec!["sh", "-c", DNF]),
        Manager::Apk => (*manager, "pkexec", vec!["sh", "-c", APK]),
        // A rolling openSUSE is moved on as a whole ("dist-upgrade", as its makers say
        // to: a plain update can leave it half way between two snapshots); a Leap
        // release takes its updates.
        Manager::Zypper if report.rolling => {
            (*manager, "pkexec", vec!["zypper", "--non-interactive", "dist-upgrade", "--auto-agree-with-licenses"])
        }
        Manager::Zypper => {
            (*manager, "pkexec", vec!["zypper", "--non-interactive", "update", "--auto-agree-with-licenses"])
        }
        // It asks for a password itself where the system wants one, which for the
        // person who set the device up it usually does not.
        Manager::RpmOstree => (*manager, "rpm-ostree", vec!["upgrade"]),
        Manager::CrumpetOs => (*manager, crumpet_os::COMMAND, vec!["install"]),
        Manager::Flatpak => (*manager, "flatpak", vec!["update", "-y", "--noninteractive"]),
        // It asks for the password itself. A restart it needs is said afterwards, not
        // made: `--no-reboot-check` keeps it from asking on a terminal nobody sees.
        Manager::Firmware => (*manager, "fwupdmgr", vec!["update", "-y", "--no-reboot-check", "--no-unreported-check"]),
    };
    report.managers.iter().map(command).collect()
}

/// The shell pieces Arch's update and repair share, run as root (where `/boot`, an
/// ESP mounted for root alone, can be read):
/// - `kernels`: each installed kernel, `<pkgbase> <release>`, from `/usr/lib/modules`.
///   Where one package has several folders there and its record names one of them, only
///   that one: `kernel-modules-hook` puts the running kernel's old folder back after an
///   update, until the restart, and nothing in `/boot` belongs to it any more;
/// - `whole <pkgbase> <release>`: are its kernel and start-up image where a boot loader
///   takes them from? Where its mkinitcpio preset says (Manjaro's `linux612` is
///   `/boot/vmlinuz-6.12-x86_64`; a unified image can be anywhere); else GRUB's
///   `/boot/vmlinuz-<pkgbase>` + `initramfs-<pkgbase>.img`;
///   limine-mkinitcpio-hook's `/boot/<machine-id>/<pkgbase>/` (CachyOS's default, which
///   takes the presets and `/boot/vmlinuz-*` away); kernel-install's and systemd-boot's
///   `<ESP>/<entry-token>/<release>/linux` + `initrd`; a unified image in `EFI/Linux`
///   (`unified`: by its release or its package's name, and never `linux` by the image of
///   an installed `linux-lts`);
/// - `regen`: the start-up images built again by the layout's own tool (limine's, else
///   mkinitcpio's presets, dracut, kernel-install), and GRUB's menu written again;
/// - `roomy`: 512 MB free on the system's disk, 150 on a `/boot` of its own;
/// - `emptied` / `mend`: packages whose record a cut or a full disk left empty (a 0-byte
///   or missing `desc`, or a 0-byte `files` where its `mtree` lists files: a package
///   with no files of its own, as `base` is, always has an empty `files`), written anew
///   from the archive of the very version they are at (`--dbonly`), after which that
///   archive is installed again as any package is, over its own files. The broken record
///   is moved aside first, to `/var/lib/pacman/crumpet-aside`: pacman refuses to install
///   over a record it cannot read ("invalid or corrupted package"), which a cut leaves as
///   often as not;
/// - `restore`: a record moved aside whose package pacman no longer knows is put back: a
///   package forgotten is "exists in filesystem" at every later update. Not one that was
///   removed since, by pacman's log;
/// - `archive <name> <version>`: that version's archive, whole, from pacman's cache, or
///   fetched where the lists still offer that version;
/// - `over <pacman's words>`: pacman, for packages whose emptied record could not be
///   written anew (`$more`): the newest version, always in the same transaction as the
///   rest of the update, with that package's own files allowed to be written over;
/// - `others`: is another program at work on the packages? Whoever took pacman's lock
///   keeps the file open until it is done (libalpm's `_alpm_handle_lock`), whatever the
///   program is called; one idle beside a lock left behind does not have it open. By
///   name only where that cannot be seen;
/// - `held` / `leave <kernel groups>`: what the person's `IgnorePkg` and `IgnoreGroup`
///   hold back (`pacman -Qu` marks it), and the groups that have one of them, named in
///   the log and left as they are, whole: `pacman -S` by name with `--noconfirm`
///   installs a held package all the same, and a kernel without its driver, or a
///   driver ahead of its kernel, starts with no picture;
/// - `ours <packages>`: those that pacman's repositories have: a kernel from the AUR, or
///   built by hand, is "target not found" to `pacman -S`, which then installs none of
///   what it was given;
/// - `upgrade <kernel groups>`: everything downloaded (`-Syuw`), the room measured,
///   everything but the kernels installed (`-Su --ignore`), then each kernel with its own
///   modules in a transaction of its own, its files checked before the next begins.
///   Never two kernels at risk at once: mkinitcpio's hook takes every image being
///   replaced away at the start of a transaction (both linux and linux-lts, A24). Not a
///   harmful partial upgrade: a kernel and its own modules (same pkgbase, or depending
///   on it by name) move together, and nothing else depends on a kernel's version. Where
///   pacman cannot leave them out (something updated needs a new one), it is all one
///   transaction, as before. Returns 75 for no room, 77 for a kernel not whole, 78 for
///   another program at work.
///
/// Its paths start at `$CRUMPET_TEST_ROOT` (unset as root: pkexec clears the
/// environment) so that tests can lay out each kind of `/boot`.
/// [Each command as Arch, CachyOS and limine-mkinitcpio-hook document it; run against
/// stand-ins only. The layouts are those seen on the Lab's CachyOS and Arch.]
macro_rules! arch_root_sh {
    () => {
        "R=${CRUMPET_TEST_ROOT:-}; C=$R/var/cache/pacman/pkg; more=; left=; keep=; foreign=; \
        has() { case \" $1 \" in *\" $2 \"*) return 0;; esac; return 1; }; \
        iskernel() { case \"$1\" in linux|linux-lts|linux-zen|linux-hardened|linux-rt|linux-rt-lts) return 0;; \
            linux-cachyos*) case \"$1\" in *-headers|*nvidia*|*zfs*) return 1;; esac; return 0;; esac; return 1; }; \
        folders() { for m in $R/usr/lib/modules/*/pkgbase; do [ -s \"$m\" ] && printf '%s %s\\n' \"$(tr -d '\\000' < \"$m\")\" \"$(basename \"$(dirname \"$m\")\")\"; done; \
            for d in $R/var/lib/pacman/local/*-*-*/; do [ -d \"$d\" ] || continue; n=$(basename \"$d\"); n=${n%-*-*}; iskernel \"$n\" || continue; \
                cat $R/usr/lib/modules/*/pkgbase 2>/dev/null | tr -d '\\000' | grep -qx \"$n\" || printf '%s -\\n' \"$n\"; done; }; \
        recorded() { grep -qsx \"usr/lib/modules/$2/pkgbase\" $R/var/lib/pacman/local/\"$1\"-*-*/files; }; \
        kernels() { all=$(folders); echo \"$all\" | while read -r k kv; do [ -n \"$k\" ] || continue; \
            [ \"$kv\" = - ] || recorded \"$k\" \"$kv\" || \
                [ -z \"$(echo \"$all\" | while read -r a b; do if [ \"$a\" = \"$k\" ] && [ \"$b\" != \"$kv\" ] && recorded \"$a\" \"$b\"; then echo y; fi; done)\" ] || continue; \
            echo \"$k $kv\"; done; }; \
        release() { [ \"$(dd if=\"$1\" bs=1 skip=514 count=4 2>/dev/null)\" = HdrS ] || return 0; \
            p=$(od -An -tu2 -j526 -N2 \"$1\" 2>/dev/null | tr -d ' '); [ -n \"$p\" ] && [ \"$p\" -gt 0 ] || return 0; \
            dd if=\"$1\" bs=1 skip=$((p + 512)) count=80 2>/dev/null | tr '\\000' '\\n' | head -n 1 | cut -d' ' -f1; }; \
        fits() { [ -s \"$1\" ] || return 1; [ \"$2\" = - ] && return 0; v=$(release \"$1\"); [ -z \"$v\" ] || [ \"$v\" = \"$2\" ]; }; \
        preset() { sed -n \"s/^[[:space:]]*$2=//p\" \"$R/etc/mkinitcpio.d/$1.preset\" 2>/dev/null | head -n 1 | tr -d \"\\\"'\"; }; \
        unified() { for f in $R/boot/EFI/Linux/*.efi $R/efi/EFI/Linux/*.efi $R/boot/efi/EFI/Linux/*.efi; do [ -s \"$f\" ] || continue; \
            b=${f##*/}; case \"$b\" in *\"$2\"*) return 0;; *\"$1\"*) ;; *) continue;; esac; \
            [ -n \"$(folders | cut -d' ' -f1 | while read -r o; do [ \"$o\" = \"$1\" ] && continue; case \"$o\" in (*\"$1\"*) case \"$b\" in (*\"$o\"*) echo y;; esac;; esac; done)\" ] || return 0; \
            done; return 1; }; \
        whole() { [ \"$2\" = - ] && return 1; p=$R/etc/mkinitcpio.d/$1.preset; [ -e \"$p\" ] && [ ! -s \"$p\" ] && return 1; \
            u=$(preset \"$1\" default_uki); [ -n \"$u\" ] && [ -s \"$R$u\" ] && return 0; \
            k=$(preset \"$1\" ALL_kver); i=$(preset \"$1\" default_image); \
            fits \"$R${k:-/boot/vmlinuz-$1}\" \"$2\" && [ -s \"$R${i:-/boot/initramfs-$1.img}\" ] && return 0; \
            fits \"$R/boot/vmlinuz-$1\" \"$2\" && [ -s \"$R/boot/initramfs-$1.img\" ] && return 0; \
            for d in $R/boot/*/\"$1\"; do for k in \"$d\"/vmlinuz*; do fits \"$k\" \"$2\" || continue; for i in \"$d\"/initramfs*; do [ -s \"$i\" ] && return 0; done; done; done; \
            for d in $R/boot/*/\"$2\" $R/efi/*/\"$2\" $R/boot/efi/*/\"$2\"; do [ -s \"$d/linux\" ] && [ -s \"$d/initrd\" ] && return 0; done; \
            unified \"$1\" \"$2\"; }; \
        all_whole() { kernels | { ok=0; while read -r pb kv; do whole \"$pb\" \"$kv\" || { echo \"Kernel files missing: $pb $kv\"; ok=77; }; done; return $ok; }; }; \
        regen() { if command -v limine-mkinitcpio >/dev/null; then limine-mkinitcpio; \
            elif command -v limine-update >/dev/null; then limine-update; \
            elif ls $R/etc/mkinitcpio.d/*.preset >/dev/null 2>&1; then mkinitcpio -P; \
            elif command -v dracut >/dev/null; then dracut --regenerate-all --force; \
            elif command -v kernel-install >/dev/null; then for m in $R/usr/lib/modules/*/vmlinuz; do kernel-install add \"$(basename \"$(dirname \"$m\")\")\" \"$m\"; done; fi; \
            r=$?; if [ -f $R/boot/grub/grub.cfg ] && command -v grub-mkconfig >/dev/null; then \
                if all_whole >/dev/null; then grub-mkconfig -o $R/boot/grub/grub.cfg || r=1; else echo \"GRUB's menu is left as it was: a kernel has no start-up image yet.\"; r=1; fi; fi; return $r; }; \
        room() { df -Pk \"$1\" 2>/dev/null | awk 'NR==2 { print int($4 / 1024) }'; }; \
        roomy() { r=$(room /); [ -z \"$r\" ] || [ \"$r\" -ge 512 ] || return 1; \
            if [ \"$(df -Pk /boot 2>/dev/null | awk 'NR==2 { print $6 }')\" = /boot ]; then r=$(room /boot); [ -z \"$r\" ] || [ \"$r\" -ge 150 ] || return 1; fi; return 0; }; \
        paths() { gzip -dc \"$1\" 2>/dev/null | grep -q '^[.]/[^.]'; }; \
        emptied() { for d in $R/var/lib/pacman/local/*-*-*/; do [ -d \"$d\" ] || continue; \
            { [ -s \"$d/desc\" ] && { [ -s \"$d/files\" ] || ! paths \"$d/mtree\"; }; } || basename \"$d\"; done; }; \
        offered() { pacman -Sddp --noconfirm --print-format '%v' \"$1\" 2>/dev/null | tail -n 1; }; \
        archive() { [ -n \"$2\" ] || return 1; \
            if [ \"$(offered \"$1\")\" = \"$2\" ]; then pacman -Swdd --noconfirm \"$1\" >/dev/null 2>&1 || pacman -Swdd --noconfirm \"$1\" >/dev/null 2>&1; fi; \
            for f in $C/\"$1-$2\"-*.pkg.tar.*; do case \"$f\" in *.sig|*.part) continue;; esac; \
                if [ -e \"$f\" ] && bsdtar -tf \"$f\" >/dev/null 2>&1; then echo \"$f\"; return 0; fi; done; return 1; }; \
        A=$R/var/lib/pacman/crumpet-aside; \
        known() { for d in $R/var/lib/pacman/local/\"$1\"-*-*/; do [ -d \"$d\" ] || continue; d=$(basename \"$d\"); [ \"${d%-*-*}\" = \"$1\" ] && return 0; done; return 1; }; \
        aside() { mkdir -p \"$A\" && rm -rf \"$A/$1\" && mv $R/var/lib/pacman/local/\"$1\" \"$A/\"; }; \
        restore() { for e in $A/*-*-*/; do [ -d \"$e\" ] || continue; e=$(basename \"$e\"); n=${e%-*-*}; \
            if known \"$n\" || awk -v n=\"$n\" '$2 == \"[ALPM]\" && $4 == n && $3 ~ /^(installed|upgraded|reinstalled|downgraded|removed)$/ { l = $3 } \
                END { exit l != \"removed\" }' $R/var/log/pacman.log 2>/dev/null; then rm -rf \"$A/$e\"; \
            else echo \"Putting back pacman's record of $e\"; mv \"$A/$e\" $R/var/lib/pacman/local/; fi; done; }; \
        mend() { n=${1%-*-*}; a=$(archive \"$n\" \"${1#\"$n\"-}\") || return 1; \
            aside \"$1\" && pacman -Udd --dbonly --noconfirm \"$a\" && rm -rf \"$A/$1\" && return 0; restore; a=; tried=1; return 1; }; \
        owned() { bsdtar -tf \"$1\" | awk '/^[.]/ || /\\/$/ { next } \
            { gsub(/(\\\\[0-7][0-7][0-7])+/, \"*\"); gsub(/[][?\\\\,[:space:]]/, \"?\"); if (length(l) + length($0) > 60000) { print \"--overwrite \" l; l = \"\" } l = l (l == \"\" ? \"\" : \",\") $0 } \
            END { if (l != \"\") print \"--overwrite \" l }'; }; \
        over() { ow=; for b in \"$@\"; do has \"$more\" \"$b\" || continue; a=$(archive \"$b\" \"$(offered \"$b\")\") || continue; \
                for e in $(emptied); do [ \"${e%-*-*}\" = \"$b\" ] && aside \"$e\"; done; ow=\"$ow $(owned \"$a\")\"; done; \
            ( set -f; [ -z \"$ow\" ] || ulimit -s 65536 2>/dev/null; exec pacman \"$@\" $ow ); r=$?; [ -z \"$ow\" ] || restore; return $r; }; \
        L=$R/var/lib/pacman/db.lck; \
        others() { [ -e \"$L\" ] || return 1; \
            if [ -d /proc/self/fd ] && find / -maxdepth 0 -lname x >/dev/null 2>&1; then \
                for f in $(find /proc/[0-9]*/fd -maxdepth 1 -lname '*/db.lck' 2>/dev/null); do [ \"$f\" -ef \"$L\" ] && return 0; done; return 1; fi; \
            for n in pacman packagekitd pamac-daemon pamac; do pgrep -x \"$n\" >/dev/null && return 0; done; return 1; }; \
        held() { LC_ALL=C pacman -Qu 2>/dev/null | while read -r n rest; do case \"$rest\" in *'[ignored]') echo \"$n\";; esac; done; }; \
        leave() { left=; [ $# -gt 0 ] || return 0; g=; hit=; for a in \"$@\" --; do \
                if [ \"$a\" != -- ]; then g=\"$g $a\"; has \"$keep\" \"$a\" && hit=\"$hit $a\"; continue; fi; \
                [ -z \"$hit\" ] || { left=\"$left$g\"; echo \"Held back in pacman's settings:$hit. Left alone, with what belongs to the same kernel:$g\"; }; \
                g=; hit=; done; }; \
        isleft() { has \"$left\" \"$1\"; }; \
        ours() { for x in \"$@\"; do has \"$foreign\" \"$x\" || printf ' %s' \"$x\"; done; }; \
        grown() { grow=; for b in $more; do if ! has \"$keep\" \"$b\" && [ -n \"$(offered \"$b\")\" ] && pacman -Swdd --noconfirm \"$b\"; then grow=\"$grow $b\"; fi; done; more=$grow; }; \
        upgrade() { others && return 78; c=0; pacman -Syuw --noconfirm || c=$?; \
            if [ $c -ne 0 ] && others; then return 78; fi; \
            keep=$(held | tr '\\n' ' '); foreign=$(pacman -Qmq 2>/dev/null | tr '\\n' ' '); leave \"$@\"; [ $c -eq 0 ] || return $c; \
            [ -z \"$more\" ] || grown; roomy || return 75; \
            ign=$(for a in \"$@\"; do [ \"$a\" = -- ] || echo \"$a\"; done | paste -sd, -); \
            rest=; for a in $more; do has \"$*\" \"$a\" || rest=\"$rest $a\"; done; \
            if [ -z \"$ign\" ] || ! pacman -Sup --noconfirm --ignore \"$ign\" $rest >/dev/null 2>&1; then \
                l=$(echo $left | tr ' ' ,); rest=; for a in $more; do isleft \"$a\" || rest=\"$rest $a\"; done; \
                over -Su --noconfirm ${l:+--ignore \"$l\"} $rest || return $?; all_whole || return 77; return 0; fi; \
            over -Su --noconfirm --ignore \"$ign\" $rest || return $?; \
            group=; for a in \"$@\" --; do \
                if [ \"$a\" != -- ]; then group=\"$group $a\"; continue; fi; \
                [ -n \"$group\" ] || continue; pb=${group# }; pb=${pb%% *}; \
                if isleft \"$pb\"; then group=; continue; fi; roomy || return 76; \
                group=$(ours $group); [ -z \"$group\" ] || over -S --noconfirm --needed $group || return $?; \
                kernels | while read -r k kv; do if [ \"$k\" = \"$pb\" ] && ! whole \"$k\" \"$kv\"; then exit 77; fi; done || return 77; \
                group=; done; \
            all_whole || return 77; return 0; }; "
    };
}

/// apt's update where only some of what waits is wanted (Mint's ignore list): those,
/// by name after the text, upgraded and nothing else installed new. Fixed text.
const APT_ONLY_THESE: &str =
    "umask 022; apt-get -o DPkg::Lock::Timeout=120 update && DEBIAN_FRONTEND=noninteractive apt-get -y \
    -o DPkg::Lock::Timeout=120 -o Dpkg::Options::=--force-confold install --only-upgrade -- \"$@\"; \
    code=$?; [ $code -eq 0 ] || apt-get clean; exit $code"; // (not shown)

/// Arch's update, run as root in one go (one password), with the kernel groups after
/// the text (`kernel_groups`, each ended by `--`): see `arch_root_sh!`. A disk that
/// filled while the packages came in stops it before anything is replaced, with
/// [`ROOM_DROPPED`]: a disk filling during the install is what left Arch without a
/// kernel. A kernel not whole afterwards ends it with [`KERNEL_NOT_WHOLE`]. Fixed text.
const PACMAN_UPDATE: &str = concat!("umask 022; ", arch_root_sh!(), "upgrade \"$@\""); // (not shown)

/// Arch's repair after a cut-off update or a full disk, run as root, with the kernel
/// groups after the text: nothing at all, not even the lock touched, while another
/// program is at work on the packages; pacman's lock taken away where nobody has it; nothing
/// at all on a nearly full disk (it reinstalled a healthy kernel there and left 409
/// broken modules, C23); package records a cut emptied mended from their own archives;
/// the update finished the safe way; what lost its files installed again, the
/// kernels among them one at a time and only where not whole, or where their modules
/// were never indexed (depmod's files are no package's: with `/boot` left whole,
/// nothing else writes them again; installed again, its files are all written anew
/// and pacman's own hook indexes them, where depmod alone would index modules a full
/// disk cut short); the start-up images built again by the layout's own tool; every
/// kernel checked. Its code says how it
/// went: 75 no room, 77 a kernel not whole, 78 another program at work, 1 a step that
/// failed, 73 all done but for packages that no archive can be had of (named in the log,
/// "Not put back: "), 0 all well. Fixed text.
///
/// What lost its files is found by pacman's own list of them, with sizes and checksums
/// (`changed`; not settings, nor what programs write): a full disk leaves files of the
/// right length with nothing in them, and a cut leaves empty ones. That takes a minute or
/// two. It is installed again at the newest version only once the whole update went in.
/// Where the update could not be, or a package is held back, or is not from pacman's
/// repositories, it is put back at the version it has (`again`), or left and named: one
/// new library among old ones can leave a system that does not start. Only a kernel with
/// no other way to be whole is still brought in new, with its modules. And start-up images
/// that are whole are not built again from files that are still damaged.
///
/// A transaction pacman's log leaves open is closed by a line of its own there, else
/// Repair would be offered for ever where nothing was left to install.
/// [Run with pacman 6.0.2 on made-up roots and repositories, not on a real Arch.]
const PACMAN_REPAIR: &str = concat!(
    "umask 022; ",
    arch_root_sh!(),
    "unindexed() { m=$R/usr/lib/modules/$1; [ \"$1\" != - ] && [ -d \"$m/kernel\" ] && { [ ! -s \"$m/modules.dep\" ] || [ ! -s \"$m/modules.dep.bin\" ]; }; }; \
    changed() { LC_ALL=C pacman -Qkk 2>&1 | awk -v r=\"$R\" '/^warning: .* [(](Size|MD5 checksum|SHA256 checksum) mismatch[)]$/ { \
        p = $2; sub(/:$/, \"\", p); f = substr($0, index($0, \": \" r \"/\") + 2 + length(r)); if (f !~ /^\\/(etc|var|srv|root)\\// && !(p in s)) { s[p] = 1; print p } }'; }; \
    again() { miss=; fs=; for q in \"$@\"; do v=$(pacman -Q \"$q\" 2>/dev/null); v=${v#* }; \
            if a=$(archive \"$q\" \"$v\"); then fs=\"$fs $a\"; else miss=\"$miss $q\"; fi; done; \
        [ -z \"$fs\" ] || pacman -Udd --noconfirm $fs || for a in $fs; do pacman -Udd --noconfirm \"$a\" || { fail=1; hurt=1; }; done; }; \
    unmended() { for q in \"$@\"; do v=$(pacman -Q \"$q\" 2>/dev/null); echo \"Not put back: $q ${v#* }\"; lack=1; has \"$foreign\" \"$q\" || hurt=1; done; }; \
    if others; then echo \"Another program is updating the system. Its lock is left alone, and nothing was changed.\"; exit 78; fi; \
    rm -f \"$L\"; fail=0; lack=; hurt=; tried=; \
    roomy || exit 75; \
    for p in $R/etc/mkinitcpio.d/*.preset; do [ -e \"$p\" ] && [ ! -s \"$p\" ] || continue; \
        echo \"Taking away the empty $p, for the kernel's install to write it again\"; rm -f \"$p\"; done; \
    restore; got=; gotk=; \
    for n0 in $(emptied); do others && exit 78; n1=${n0%-*-*}; \
        if mend \"$n0\"; then echo \"Mending the empty record of $n0\"; if iskernel \"$n1\"; then gotk=\"$gotk $a\"; else got=\"$got $a\"; fi; else more=\"$more $n1\"; fi; done; \
    [ -z \"$got\" ] || pacman -Udd --noconfirm $got || for a in $got; do pacman -Udd --noconfirm \"$a\" || fail=1; done; \
    for a in $gotk; do roomy || exit 75; pacman -Udd --noconfirm \"$a\" || fail=1; done; \
    wants=$more; upgrade \"$@\"; c=$?; restore; case $c in 75|76|78) exit $c;; esac; \
    behind=; [ $c -eq 0 ] || [ $c -eq 77 ] || { fail=1; behind=y; }; \
    [ -z \"$behind\" ] || echo \"The system's updates could not be installed, so nothing is brought in ahead of them: what lost its files is put back at the version it had.\"; \
    empty=$(emptied); for n0 in $empty; do [ -z \"$wants\" ] || unmended \"${n0%-*-*}\"; [ -z \"$tried\" ] || fail=1; done; \
    echo \"Checking the files of every package. This can take a few minutes.\"; hit=$(changed); \
    kin=$(for a in \"$@\"; do [ \"$a\" = -- ] || echo \"$a\"; done); \
    broken=$( { pacman -Qkq 2>/dev/null | cut -d' ' -f1; echo \"$hit\"; } | sort -u | grep -v '^$' | grep -vxF \"$kin\"); \
    own=; rest=; for b in $broken; do if has \"$(echo $empty)\" \"$b-$(pacman -Q \"$b\" 2>/dev/null | cut -d' ' -f2)\"; then continue; fi; \
        if [ -n \"$behind\" ] || has \"$keep\" \"$b\" || has \"$foreign\" \"$b\"; then own=\"$own $b\"; else rest=\"$rest $b\"; fi; done; \
    [ -z \"$own\" ] || { again $own; unmended $miss; }; \
    [ -z \"$rest\" ] || pacman -S --noconfirm $rest || for b in $rest; do pacman -S --noconfirm \"$b\" || { fail=1; hurt=1; }; done; \
    group=; for a in \"$@\" --; do \
        if [ \"$a\" != -- ]; then group=\"$group $a\"; continue; fi; \
        [ -n \"$group\" ] || continue; pb=${group# }; pb=${pb%% *}; \
        bad=$(kernels | while read -r k kv; do if [ \"$k\" = \"$pb\" ] && { ! whole \"$k\" \"$kv\" || unindexed \"$kv\"; }; then echo \"$pb\"; fi; done); \
        lost=$( { pacman -Qkq $group 2>/dev/null | cut -d' ' -f1; for b in $group; do has \"$(echo $hit)\" \"$b\" && echo \"$b\"; done; echo \"$bad\"; } | sort -u | grep -v '^$'); \
        if [ -n \"$lost\" ]; then roomy || exit 75; names=$(ours $group); \
            if isleft \"$pb\" || [ -n \"$behind\" ] || [ \"$names\" != \"$group\" ]; then again $lost; \
                if [ -n \"$bad\" ] && has \"$miss\" \"$pb\" && ! isleft \"$pb\" && has \"$names\" \"$pb\"; then more=$wants; over -S --noconfirm $names || fail=1; else unmended $miss; fi; \
            else pacman -S --noconfirm $group || fail=1; fi; fi; group=; done; \
    if [ -n \"$hurt\" ] && all_whole >/dev/null; then echo \"The start-up images are left as they were: they would be built from files that are still damaged.\"; \
    else regen || fail=1; fi; all_whole || exit 77; [ $fail -eq 0 ] || exit 1; \
    if awk '/[[]ALPM[]] transaction started/ { o = 1 } /[[]ALPM[]] transaction completed/ || /[[]CRUMPET[]] repair completed/ { o = 0 } END { exit !o }' $R/var/log/pacman.log 2>/dev/null; then \
        printf '[%s] [CRUMPET] repair completed\\n' \"$(date +%Y-%m-%dT%H:%M:%S%z)\" >> $R/var/log/pacman.log; fi; \
    [ -z \"$lack\" ] || exit 73; exit 0"
); // (not shown)

/// The code the Arch scripts end with when a kernel is not whole afterwards.
const KERNEL_NOT_WHOLE: i32 = 77;

/// The code [`PACMAN_UPDATE`] ends with when the room went between downloading and
/// installing. (pacman's own codes are 0 and 1.)
const ROOM_DROPPED: i32 = 75;
/// The same, once some of it was installed (everything but the kernels, or some of
/// them): it must not be said that nothing was changed (A06).
const ROOM_WENT_PART: i32 = 76;
/// Another program is changing the system's packages (it has pacman's lock open):
/// the scripts leave its lock, and everything else, as they are.
const OTHER_AT_WORK: i32 = 78;
/// Repair did all it could, and some packages could not be put back.
const NOT_ALL_PUT_BACK: i32 = 73;
/// How the script names each of them in what it prints, before name and version.
const NOT_PUT_BACK: &str = "Not put back: "; // (not shown)
/// The least free room, in megabytes, on the system's disk once the updates are
/// downloaded, for them to be unpacked.
const ROOM_TO_INSTALL: u64 = 512;

/// Is this running as the administrator? (By the process's own word on Linux.)
fn is_root(host: &dyn Host) -> bool {
    host.read("/proc/self/status").is_some_and(|status| {
        status
            .lines()
            .any(|line| line.strip_prefix("Uid:").is_some_and(|ids| ids.split_whitespace().nth(1) == Some("0")))
    })
}

/// Install every waiting update. `line` receives what the tools print. Stops at the
/// first tool that fails.
pub fn update(host: &dyn Host, report: &Report, line: &mut dyn FnMut(&str)) -> Result<()> {
    update_waiting(host, report, &[], line)
}

/// The same, through only the tools that have something waiting in `pending`: with
/// nothing but Flatpak apps to update, nobody is asked for a password for the system's
/// packages. With nothing known to be waiting, every tool is run.
pub fn update_waiting(host: &dyn Host, report: &Report, pending: &[Pending], line: &mut dyn FnMut(&str)) -> Result<()> {
    update_telling(host, report, pending, &mut |told| {
        if let Tell::Line(text) = told {
            line(text);
        }
    })
}

/// The same, telling as well where a new image of the system is ([`Step`]), which its
/// updater does not print. Each step begun, and every ten seconds of its download, are
/// lines for the log too.
pub fn update_telling(host: &dyn Host, report: &Report, pending: &[Pending], tell: &mut dyn FnMut(Tell)) -> Result<()> {
    if report.managers.is_empty() {
        return Err(Error::Unsupported("There is nothing here that Crumpet Market can update.".to_string()));
    }
    let wanted = |manager: &Manager| pending.is_empty() || pending.iter().any(|p| p.manager == *manager);
    // Already the administrator (a server's root shell, `sudo crumpet-fetch`): there is
    // nobody to ask, and the tools are run as they are.
    let root = is_root(host);
    for (manager, program, args) in update_commands(report).into_iter().filter(|(manager, _, _)| wanted(manager)) {
        let (program, args) = match (program, root) {
            ("pkexec", true) => (args[0], args[1..].to_vec()),
            _ => (program, args),
        };
        if program == "pkexec" && !host.has("pkexec") {
            return Err(crate::said::no_password_prompt());
        }
        // (Asked to install with nothing newer out, Crumpet OS answers that as a
        // failure, and what comes after it would not be updated.)
        if manager == Manager::CrumpetOs && pending.is_empty() && crumpet_os::pending(host)?.is_empty() {
            continue;
        }
        // A new release of a whole-image system is moved to, not upgraded within.
        let release = pending.iter().filter(|p| p.manager == manager).find_map(|p| p.release.as_deref());
        let mut args = match release {
            Some(target) => vec!["rebase", target],
            None => args,
        };
        // Mint with packages its Update Manager ignores: only the others are upgraded,
        // by name (`apt-get upgrade` would take them all).
        let ignored = if manager == Manager::Apt { mint_ignored(host) } else { Vec::new() };
        let allowed: Vec<String> = match ignored.is_empty() {
            true => Vec::new(),
            false => pending_for(host, Manager::Apt)
                .unwrap_or_default()
                .into_iter()
                .filter(|p| !ignores(&ignored, &p.name, &p.to))
                .map(|p| p.name)
                .collect(),
        };
        if !ignored.is_empty() {
            if allowed.is_empty() {
                continue;
            }
            // (As the administrator the shell is the program itself.)
            args = match program {
                "pkexec" => vec!["sh", "-c", APT_ONLY_THESE, "sh"],
                _ => vec!["-c", APT_ONLY_THESE, "sh"],
            };
            args.extend(allowed.iter().map(String::as_str));
        }
        // Arch's kernels, each with its own modules, to be installed one at a time.
        let groups = if manager == Manager::Pacman { kernel_group_args(host) } else { Vec::new() };
        if !groups.is_empty() {
            args.push("sh");
            args.extend(groups.iter().map(String::as_str));
        }
        tell(Tell::Line(&format!("Updating through {}…", manager.label())));
        if manager == Manager::RpmOstree {
            update_image(host, program, &args, tell)?;
        } else {
            run_updater(host, manager, program, &args, &mut |text| tell(Tell::Line(text)))?;
        }
    }
    Ok(())
}

/// `rpm-ostree` bringing in a new image, with its steps told as it goes.
fn update_image(host: &dyn Host, program: &str, args: &[&str], tell: &mut dyn FnMut(Tell)) -> Result<()> {
    const EVERY: std::time::Duration = std::time::Duration::from_secs(10);
    let mut steps = image_steps::Steps::new(!layered_packages(host).is_empty());
    let mut logged: Option<(u32, std::time::Instant)> = None;
    run_updater_hearing(host, Manager::RpmOstree, program, args, &mut |said| match said {
        Said::Line(text) => tell(Tell::Line(text)),
        Said::Heard(heard) => {
            let Some(step) = steps.heard(&heard) else { return };
            if logged.is_none_or(|(number, at)| number != step.number || (step.bytes > 0 && at.elapsed() >= EVERY)) {
                logged = Some((step.number, std::time::Instant::now()));
                tell(Tell::Line(&step.line()));
            }
            tell(Tell::Step(&step));
        }
    })
}

/// Run one updater to its end, and put what went wrong in words.
fn run_updater(
    host: &dyn Host,
    manager: Manager,
    program: &str,
    args: &[&str],
    line: &mut dyn FnMut(&str),
) -> Result<()> {
    run_updater_hearing(host, manager, program, args, &mut |said| {
        if let Said::Line(text) = said {
            line(text);
        }
    })
}

/// The same, with what `rpm-ostree` tells besides printing.
fn run_updater_hearing(
    host: &dyn Host,
    manager: Manager,
    program: &str,
    args: &[&str],
    tell: &mut dyn FnMut(Said),
) -> Result<()> {
    // The end of what it says is kept: where it explains its own failure, that is
    // what is told, in a plain sentence.
    let mut last: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    // Held for the whole update where systemd is: the lid closed, suspend, or
    // "Restart now" pressed elsewhere waits for it, and cannot cut it part way.
    // (Its own code is the updater's: what follows reads it as before.)
    let mut inhibited: Vec<&str> = Vec::new();
    const INHIBIT: [&str; 4] =
        ["--what=shutdown:sleep:idle", "--mode=block", "--who=Crumpet Market", "--why=Updating the system"]; // (not shown)
                                                                                                             // Asked first, for a moment: outside a desktop session (started by a service)
                                                                                                             // polkit refuses it ("Interactive authentication required"), and the update,
                                                                                                             // behind it, never ran. Then it goes ahead without, and the log says so.
    let inhibit = host.has("systemd-inhibit") && {
        let mut probe = INHIBIT.to_vec();
        probe.push("true");
        match host.run_briefly("systemd-inhibit", &probe, 10) {
            Ok(out) if out.code != 0 => {
                let said = format!("{}\n{}", out.stderr, out.stdout);
                let why = said.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default().to_string();
                tell(Said::Line(&format!("Shutdown and sleep are not held off during this update: {why}")));
                false
            }
            // (Not known: tried as before.)
            _ => true,
        }
    };
    let (run, run_args): (&str, &[&str]) = match inhibit {
        true => {
            inhibited.extend(INHIBIT);
            inhibited.push(program);
            inhibited.extend_from_slice(args);
            ("systemd-inhibit", &inhibited)
        }
        false => (program, args),
    };
    let mut each = |said: Said| {
        if let Said::Line(text) = said {
            if last.len() == 60 {
                last.pop_front();
            }
            last.push_back(text.to_string());
        }
        tell(said);
    };
    let code = match manager {
        Manager::RpmOstree => host.stream_image(run, run_args, &mut each),
        _ => host.stream(run, run_args, &mut |text| each(Said::Line(text))),
    }?;
    match code {
        // apt done, but dpkg's own list says something was left part way: never
        // "System updated" over that.
        // pacman done, but a kernel's files are not back: never "System updated".
        0 if manager == Manager::Pacman && !arch_kernels_missing(host).is_empty() => {
            Err(crate::said::kernel_files_missing())
        }
        0 if manager == Manager::Apt => {
            let (reinstall, unfinished) = dpkg_left(host);
            match reinstall.len() + unfinished.len() {
                0 => Ok(()),
                left => Err(crate::said::left_half_installed(left, "")),
            }
        }
        0 => Ok(()),
        // (Which disk ran short: a `/boot` of its own, else the system's.)
        KERNEL_NOT_WHOLE if manager == Manager::Pacman => Err(crate::said::kernel_files_missing()),
        OTHER_AT_WORK if manager == Manager::Pacman => Err(busy(manager.label())),
        code @ (ROOM_DROPPED | ROOM_WENT_PART) if manager == Manager::Pacman => {
            let part = code == ROOM_WENT_PART;
            let boot = room_at(host, "/boot").filter(|(free, own)| *own && *free < ROOM_FOR_BOOT);
            Err(match boot {
                Some((free, _)) => crate::said::room_went(true, free, ROOM_FOR_BOOT, part),
                None => {
                    crate::said::room_went(false, room_at(host, "/").map_or(0, |(free, _)| free), ROOM_TO_INSTALL, part)
                }
            })
        }
        // zypper's way of saying it is done and a restart is wanted (102), or that it
        // updated itself (103): not failures.
        102 | 103 if manager == Manager::Zypper => Ok(()),
        // pkexec's own codes: the prompt was closed, or permission was refused.
        // (126: its prompt was closed; 127: not allowed, the password refused three times
        // over among them, which "wasn't given" misreported.)
        126 if program == "pkexec" => Err(crate::said::password_not_given_for_system()),
        127 if program == "pkexec" => Err(crate::said::password_refused_for_system()),
        code => {
            let said = last.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
            // A source that could not be read stops apt for everything: named, with
            // the way to switch it off.
            // pacman that stopped: the kernels first, then "stopped partway" where its
            // log says it had begun changing things.
            if manager == Manager::Pacman {
                // (Another program took the lock meanwhile: what looks unfinished is
                // its work, and no Repair's.)
                if pacman_at_work(host).is_some() {
                    return Err(busy(manager.label()));
                }
                if !arch_kernels_missing(host).is_empty() {
                    return Err(crate::said::kernel_files_missing());
                }
                // (Only by its log: "Errors occurred, no packages were upgraded" is
                // also said, truly, of a conflict found before anything changed.)
                if pacman_unfinished(host) {
                    return Err(crate::said::stopped_partway(&apt_cause(&said)));
                }
            }
            if manager == Manager::Apt {
                if let Some(error) = apt_source_broken(host, &said) {
                    return Err(error);
                }
                // What apt left part way is said, with what stopped it, and Repair.
                let (reinstall, unfinished) = dpkg_left(host);
                let left = reinstall.len() + unfinished.len();
                if left > 0 {
                    return Err(crate::said::left_half_installed(left, &apt_cause(&said)));
                }
            }
            // (Crumpet OS's command ends with one plain sentence, made to be read.)
            if manager == Manager::CrumpetOs {
                return Err(crumpet_os::refused(&said));
            }
            Err(known_failure(manager.label(), &said).unwrap_or_else(|| {
                // Its own last word on what went wrong, where it said one: never
                // "code 1" alone.
                match apt_cause(&said) {
                    cause if !cause.is_empty() => crate::said::update_stopped(manager.label(), &cause),
                    _ => Error::Unsupported(format!(
                        "{} stopped with an error (code {code}). The details show what it said.",
                        manager.label()
                    )),
                }
            }))
        }
    }
}

/// The command that brings one waiting update in and nothing else, where the tool can
/// do that and leave the system sound. `None` where it cannot: pacman's packages are
/// built against each other as they stand that day, so one brought forward alone can
/// stop working (or stop others), and a system that is one image has no parts to
/// update. Those are updated with everything else.
///
/// [The apt and dnf commands have not been run on a real machine.]
pub fn update_one_command(pending: &Pending) -> Option<(&'static str, Vec<&str>)> {
    let name = pending.name.as_str();
    // The name goes to the tool as one word of its own; one that could be read as an
    // option, or is not a name at all, is not passed on.
    let plain = !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "+-._:".contains(c));
    if !plain || pending.release.is_some() {
        return None;
    }
    match pending.manager {
        Manager::Flatpak => Some(("flatpak", vec!["update", "-y", "--noninteractive", name])),
        Manager::Apt => Some((
            "pkexec",
            vec![
                "env",
                "DEBIAN_FRONTEND=noninteractive",
                "apt-get",
                "-y",
                "-o",
                "Dpkg::Options::=--force-confold",
                "install",
                "--only-upgrade",
                name,
            ],
        )),
        Manager::Dnf => Some(("pkexec", vec!["dnf", "-y", "upgrade", name])),
        // (zypper's too are only updated together: on a rolling openSUSE one package
        // moved alone can break what it shares libraries with.)
        // (apk the same: Alpine updates its packages together.)
        Manager::Pacman
        | Manager::Zypper
        | Manager::Apk
        | Manager::RpmOstree
        | Manager::CrumpetOs
        | Manager::Firmware => None,
    }
}

/// Install one waiting update by itself. `line` receives what the tool prints.
pub fn update_one(host: &dyn Host, pending: &Pending, line: &mut dyn FnMut(&str)) -> Result<()> {
    let Some((program, args)) = update_one_command(pending) else {
        return Err(Error::Unsupported(format!(
            "{} updates everything together, not one package alone.",
            pending.manager.label()
        )));
    };
    if program == "pkexec" && !host.has("pkexec") {
        return Err(crate::said::no_password_prompt());
    }
    line(&format!("Updating through {}…", pending.manager.label()));
    run_updater(host, pending.manager, program, &args, line)
}

/// How far an update has got, worked out from what the tools print as they go.
/// Counted in packages: `total` is how many were waiting when it began.
pub struct Progress {
    total: usize,
    /// Finished by the tools that have already run.
    before: usize,
    /// Finished by the tool running now.
    now: usize,
    /// How many of the total a new image of the whole system stands for. It is one
    /// thing waiting, and takes far longer than any app beside it.
    image: usize,
    /// That is what is running now, and how far it is, 0 to 1.
    in_image: Option<f32>,
}

/// How much of the bar a new image of the system has where apps wait beside it, to
/// one part for them all. (190 of 205 seconds on a Kinoite box with Firefox waiting
/// too; less than that here, as a big app on a slow line takes longer.)
const IMAGE_TO_APPS: usize = 4;

impl Progress {
    pub fn new(total: usize) -> Progress {
        Progress { total, before: 0, now: 0, image: 1, in_image: None }
    }

    /// Counted from what is waiting, where a new image of the system counts for what
    /// it is.
    pub fn of(pending: &[Pending]) -> Progress {
        let others = pending.iter().filter(|p| p.manager != Manager::RpmOstree).count();
        match pending.len() - others {
            0 => Progress::new(others),
            _ => {
                let image = (others * IMAGE_TO_APPS).max(1);
                Progress { image, ..Progress::new(others + image) }
            }
        }
    }

    /// The new image of the system is at this step; the answer is the share done so far.
    pub fn step(&mut self, step: &Step) -> f32 {
        self.in_image = Some(step.share);
        self.share_of(self.before, step.share * self.image as f32)
    }

    /// Take one line of output; the answer is the share done so far, 0 to 1.
    pub fn line(&mut self, line: &str) -> f32 {
        let line = line.trim();
        let begins = line.strip_prefix("Updating through ");
        if let (None, Some(at)) = (begins, self.in_image) {
            // What rpm-ostree prints counts nothing, but for a percentage of its own.
            let at = percent_in(line).map_or(at, |percent| at.max(percent));
            self.in_image = Some(at);
            return self.share_of(self.before, at * self.image as f32);
        }
        // "(3/12) upgrading foo" (pacman), "[ 3/12] Upgrading foo" (dnf): the tool's
        // own count, taken as a share of what it had to do.
        let counted = || -> Option<(usize, usize)> {
            let inner = line.strip_prefix(['(', '['])?.split([')', ']']).next()?;
            let (done, of) = inner.split_once('/')?;
            Some((done.trim().parse().ok()?, of.trim().parse().ok()?))
        };
        let lower = line.to_ascii_lowercase();
        let placing =
            ["upgrading", "installing", "reinstalling", "downgrading"].iter().any(|word| lower.contains(word));
        if let Some(tool) = begins {
            // The next tool begins (see `update`): the one before it is done.
            self.before += if self.in_image.take().is_some() { self.image } else { self.now };
            self.now = 0;
            self.in_image = tool.starts_with(Manager::RpmOstree.label()).then_some(0.0);
        } else if let (Some((done, of)), true) = (counted(), placing) {
            // dnf counts steps, several to a package: as a share of what is left.
            let left = self.total.saturating_sub(self.before);
            self.now = if of > left && of > 0 { done * left / of } else { done };
        } else if let Some(percent) = percent_in(line) {
            // A tool that says how far through one thing it is: that share of the one
            // it is on.
            return self.share_of(self.before + self.now, percent);
        } else if line.starts_with("Setting up ") {
            // (not shown)
            // apt, one line for each package put in place.
            self.now += 1;
        } else if ["Updating ", "Installing "].iter().any(|start| line.starts_with(start)) && line.contains('/') {
            // Flatpak says so as it starts on each one: those before it are done.
            self.now += 1;
            return self.share(self.before + self.now - 1);
        }
        self.share(self.before + self.now)
    }

    fn share_of(&self, done: usize, part: f32) -> f32 {
        match self.total {
            0 => 0.0,
            total => ((done as f32 + part) / total as f32).min(0.97),
        }
    }

    fn share(&self, done: usize) -> f32 {
        match self.total {
            0 => 0.0,
            // Never quite full while it is still working: the last one may take a while.
            total => (done as f32 / total as f32).min(0.97),
        }
    }
}

/// "Receiving objects: 45% (120/266)": the 45, as a share.
fn percent_in(line: &str) -> Option<f32> {
    let before = line.split('%').next().filter(|_| line.contains('%'))?;
    let digits: String =
        before.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    digits.parse::<f32>().ok().filter(|p| *p <= 100.0).map(|p| p / 100.0)
}

/// Fetch fresh package lists where a check relies on the ones on disk (apt, zypper, apk). Asks for a
/// password. Other systems fetch what they need while checking, or must not refresh
/// without updating (pacman).
pub fn refresh_lists(host: &dyn Host, report: &Report, line: &mut dyn FnMut(&str)) -> Result<()> {
    // (apk the same way: a fresh postmarketOS had none of its lists, so neither its
    // packages nor its updates were seen.)
    let tool = match () {
        _ if report.managers.contains(&Manager::Apt) => "apt-get",
        _ if report.managers.contains(&Manager::Zypper) => "zypper",
        _ if report.managers.contains(&Manager::Apk) => "apk",
        _ => return Ok(()),
    };
    const APK: &str = "umask 022; apk update && touch /var/cache/apk"; // (not shown)
    let command: &[&str] = match tool {
        "zypper" => &["zypper", "--non-interactive", "refresh"], // (not shown)
        "apk" => &["sh", "-c", APK],
        _ => &["apt-get", "update"],
    };
    // What it says is kept: a source it could not read is named from it, with the
    // way to switch it off (Check again said only, and for ever, that the lists had
    // not been fetched yet).
    let mut said = String::new();
    let mut hear = |text: &str| {
        said.push_str(text);
        said.push('\n');
        line(text);
    };
    let ran = match is_root(host) {
        true => host.stream(command[0], &command[1..], &mut hear)?,
        false => host.stream("pkexec", command, &mut hear)?,
    };
    if tool == "apt-get" && !matches!(ran, 126 | 127) {
        if let Some(broken) = apt_source_broken(host, &said) {
            return Err(broken);
        }
    }
    match ran {
        // apt that reached no server, or only some, says so and ends well, keeping the old
        // lists: nothing newer in those is no "up to date".
        0 if tool == "apt-get" && apt_sources::some_not_fetched(&said) => Err(crate::said::lists_not_fetched()),
        0 => Ok(()),
        126 | 127 => Err(Error::Unsupported(
            "The password prompt was closed, so the list of updates was not refreshed.".to_string(),
        )),
        code => Err(Error::Unsupported(format!(
            "{} could not refresh its lists (code {code}).",
            if tool == "apt-get" { "apt" } else { tool }
        ))),
    }
}

/// A made-up machine for the demo and for previews of other devices: it has the shape of
/// `platform` and a few updates waiting, which "installing" clears. One of them is for
/// harbor, an app the demo catalog has as installed by the system's packages.
pub fn demo_host(platform: &Platform) -> FakeHost {
    use crumpet_fetch::platform::LinuxFamily;
    let mut host = FakeHost {
        install_lines: vec![
            "Fetching the newest packages…".to_string(),
            "Installing updates…".to_string(),
            "Done. (Nothing was changed: this is the demo.)".to_string(),
        ],
        // A package file the demo "installs" is read as if it were one; the made-up
        // maker Larkspur's sets up its own source.
        package_files: true,
        package_sources: vec![
            ("larkspur".to_string(), "apt.larkspur.example".to_string()),
            ("bramble".to_string(), "apt.bramble.example".to_string()),
        ],
        ..FakeHost::default()
    };
    match platform.os {
        Os::Linux => {}
        Os::Windows => {
            return host
                .command("cmd /C ver", 0, "\nMicrosoft Windows [Version 10.0.26100.2314]\n")
                .var("PROCESSOR_IDENTIFIER", "Example Family 25 Model 80")
                .var("COMPUTERNAME", "DEMO-PC")
        }
        Os::MacOs => {
            return host
                .command("sw_vers -productVersion", 0, "15.1\n")
                .command("sw_vers -buildVersion", 0, "24B83\n")
                .command("sysctl -n machdep.cpu.brand_string", 0, "Example M-series\n")
                .command("sysctl -n hw.memsize", 0, "17179869184\n")
        }
        Os::Android | Os::Ios => return host,
    }
    let family = platform.linux.as_ref().map(|l| l.family);
    let (id, pretty, version) = match family {
        Some(LinuxFamily::CrumpetOs) => ("crumpetos", platform.os_name.clone(), "ID_LIKE=arch\n".to_string()),
        Some(LinuxFamily::Arch) => ("arch", platform.os_name.clone(), "BUILD_ID=rolling\n".to_string()),
        Some(LinuxFamily::Fedora) => (
            "fedora",
            platform.os_name.clone(),
            "VERSION=\"41 (Workstation Edition)\"\nSUPPORT_END=2025-12-15\n".to_string(),
        ),
        _ if platform.os_name.starts_with("Ubuntu") => {
            ("ubuntu", format!("{} LTS", platform.os_name), "VERSION=\"24.04.1 LTS (Noble Numbat)\"\n".to_string())
        }
        _ => ("debian", platform.os_name.clone(), "VERSION=\"12 (bookworm)\"\n".to_string()),
    };
    host = host
        .file("/etc/os-release", &format!("ID={id}\nPRETTY_NAME=\"{pretty}\"\n{version}"))
        .file("/proc/sys/kernel/osrelease", "6.11.5-demo\n")
        .file("/proc/sys/kernel/hostname", "demo-computer\n")
        .file("/proc/cpuinfo", &"processor\t: 0\nmodel name\t: Example Processor 5600\n\n".repeat(8))
        .file("/proc/meminfo", "MemTotal:       16303428 kB\n")
        .file("/usr/lib/modules", "")
        .file("/usr/lib/modules/6.11.5-demo", "")
        .command("df -Pk /", 0, "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/demo 488245288 265400000 222845288 55% /\n")
        .var("XDG_CURRENT_DESKTOP", "KDE")
        .var("XDG_SESSION_TYPE", "wayland")
        .program("pkexec");
    // On the demo's Arch, what a run of pacman prints, so that a log looks as one does
    // (its last line still says that nothing was changed).
    if family == Some(LinuxFamily::Arch) {
        let pacman = [
            ":: Synchronizing package databases...", // (not shown)
            " core is up to date", // (not shown)
            " extra downloading...", // (not shown)
            ":: Starting full system upgrade...", // (not shown)
            "resolving dependencies...", // (not shown)
            "looking for conflicting packages...", // (not shown)
            "", // (not shown)
            "Packages (6) firefox-132.0-1  harbor-5.3.1-1  linux-6.11.6.arch1-1  mesa-1:24.2.6-1  openssl-3.4.0-1  systemd-256.8-1", // (not shown)
            "", // (not shown)
            "Total Download Size:   214.73 MiB", // (not shown)
            "Total Installed Size:  612.40 MiB", // (not shown)
            "Net Upgrade Size:        3.12 MiB", // (not shown)
            "", // (not shown)
            ":: Proceed with installation? [Y/n] ", // (not shown)
            ":: Retrieving packages...", // (not shown)
            " linux-6.11.6.arch1-1-x86_64 downloading...", // (not shown)
            " firefox-132.0-1-x86_64 downloading...", // (not shown)
            " mesa-1:24.2.6-1-x86_64 downloading...", // (not shown)
            "checking keyring...", // (not shown)
            "checking package integrity...", // (not shown)
            "loading package files...", // (not shown)
            "checking for file conflicts...", // (not shown)
            "checking available disk space...", // (not shown)
            ":: Processing package changes...", // (not shown)
            "(1/6) upgrading firefox", // (not shown)
            "(2/6) upgrading harbor", // (not shown)
            "(3/6) upgrading linux", // (not shown)
            "(4/6) upgrading mesa", // (not shown)
            "(5/6) upgrading openssl", // (not shown)
            "(6/6) upgrading systemd", // (not shown)
            ":: Running post-transaction hooks...", // (not shown)
            "(1/4) Creating system user accounts...", // (not shown)
            "(2/4) Updating module dependencies...", // (not shown)
            "(3/4) Updating linux initcpios...", // (not shown)
            "(4/4) Arming ConditionNeedsUpdate...", // (not shown)
            "Done. (Nothing was changed: this is the demo.)", // (not shown)
        ]
        .map(String::from)
        .to_vec();
        host.tool_lines.push(("pacman".to_string(), pacman));
    }
    // And what Flatpak prints for the demo's apps, on every Linux.
    let flatpak = [
        "Looking for updates…", // (not shown)
        "",                     // (not shown)
        "        ID                                     Branch    Op    Remote     Download", // (not shown)
        " 1. [✓] org.mozilla.firefox                    stable    u     flathub    92.4 MB / 104.1 MB", // (not shown)
        " 2. [✓] org.freedesktop.Platform.GL.default    24.08     u     flathub    61.0 MB / 158.3 MB", // (not shown)
        " 3. [✓] org.gnome.Platform                     47        u     flathub    23.7 MB / 381.2 MB", // (not shown)
        "",                     // (not shown)
        "Updates complete.",    // (not shown)
        "Done. (Nothing was changed: this is the demo.)",
    ]
    .map(String::from)
    .to_vec();
    host.tool_lines.push(("flatpak".to_string(), flatpak));
    host = match family {
        Some(LinuxFamily::Arch) => host
            .program("pacman")
            .program("checkupdates")
            .command(
                "checkupdates",
                0,
                "linux 6.11.5.arch1-1 -> 6.11.6.arch1-1\nmesa 1:24.2.5-1 -> 1:24.2.6-1\nfirefox 131.0.3-1 -> 132.0-1\n\
                 systemd 256.7-1 -> 256.8-1\nopenssl 3.3.2-1 -> 3.4.0-1\nharbor 5.2.0-1 -> 5.3.1-1\n",
            )
            .then("checkupdates", 2, ""),
        // (With pacman there, as in the real image, to be left alone.)
        Some(LinuxFamily::CrumpetOs) => {
            let state = |more: &str| format!(r#"{{"running":"1",{more}"failed":null,"busy":false,"tested":"1","packages":["fernshell"]}}"#);
            let (now, waits) = (r#""available":"2","waiting":null,"previous":null,"#, r#""waiting":"2","previous":null,"#);
            host.tool_lines.push((
                crumpet_os::COMMAND.to_string(),
                ["Fetching version 2: 12%", "Fetching version 2: 61%", "Version 2 starts at the next restart."] // (not shown)
                    .into_iter()
                    .chain(["Done. (Nothing was changed: this is the demo.)"])
                    .map(String::from)
                    .collect(),
            ));
            host.program("pacman")
                .program(crumpet_os::COMMAND)
                .command("crumpet-os-update status", 0, &state(r#""waiting":null,"previous":null,"#)) // (not shown)
                .command("crumpet-os-update check", 0, &state(now)) // (not shown)
                .then("crumpet-os-update status", 0, &state(waits)) // (not shown)
                .then("crumpet-os-update check", 0, &state(waits)) // (not shown)
        }
        Some(LinuxFamily::Fedora) => host
            .program("dnf")
            .command(
                "dnf -q check-update",
                100,
                "\nkernel.x86_64  6.11.6-300.fc41  updates\nmesa-dri-drivers.x86_64  24.2.6-1.fc41  updates\n\
                 firefox.x86_64  132.0-2.fc41  updates\nsystemd.x86_64  256.8-1.fc41  updates\nopenssl-libs.x86_64  1:3.2.2-9.fc41  updates\n",
            )
            .then("dnf -q check-update", 0, "")
            // And a firmware update, for a keyboard that is plugged in.
            .program("fwupdmgr")
            .command(
                "fwupdmgr get-updates --json --no-unreported-check",
                0,
                r#"{"Devices":[{"Name":"Example Keyboard K2","Version":"1.0.4","Releases":[{"Version":"1.1.0"}]}]}"#,
            )
            .then("fwupdmgr get-updates --json --no-unreported-check", 2, "")
            .command("fwupdmgr get-devices --json --no-unreported-check", 0, r#"{"Devices":[]}"#),
        Some(LinuxFamily::Debian) => host
            .program("apt-get")
            .command(
                "apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade",
                0,
                "Reading package lists...\nInst linux-image-generic [6.8.0-47.47] (6.8.0-48.48 Ubuntu:24.04/noble-updates [amd64])\n\
                 Inst libgl1-mesa-dri [24.0.9-0ubuntu0.1] (24.0.9-0ubuntu0.2 Ubuntu:24.04/noble-updates [amd64])\n\
                 Inst firefox [131.0.3] (132.0 Ubuntu:24.04/noble-updates [amd64])\n\
                 Inst systemd [255.4-1ubuntu8.4] (255.4-1ubuntu8.5 Ubuntu:24.04/noble-updates [amd64])\n\
                 Inst openssl [3.0.13-0ubuntu3.4] (3.0.13-0ubuntu3.5 Ubuntu:24.04/noble-security [amd64])\n\
                 Inst harbor [5.0.3+ds1-2ubuntu1] (5.3.1+ds1-1 Ubuntu:24.04/noble-updates [amd64])\n\
                 Conf openssl (3.0.13-0ubuntu3.5 Ubuntu:24.04/noble-security [amd64])\n",
            )
            .then("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, "Reading package lists...\n"),
        _ => host,
    };
    if platform.linux.as_ref().is_some_and(|l| l.flatpak) {
        let user = command_line("flatpak", FLATPAK_WAITING[0]);
        let system = command_line("flatpak", FLATPAK_WAITING[1]);
        let waiting = "Looking for updates…\n\n 1.\t   \tio.quillpad.Quillpad\tstable\tu\tflathub\t< 2.1 MB\n\nProceed with these changes to the user installation? [Y/n]: n\n";
        host = host
            .program("flatpak")
            .command(&user, 1, waiting)
            .then(&user, 0, "Looking for updates…\n\nNothing to update.\n")
            .command(&system, 0, "Looking for updates…\n\nNothing to update.\n");
    }
    host
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_are_asked_for_english_and_flatpak_without_losing_the_persons_language() {
        let set = |program: &str, name: &str| {
            let mut command = Command::new(program);
            in_english(program, &mut command);
            let value = command.get_envs().find(|(key, _)| *key == name).and_then(|(_, value)| value);
            value.map(|value| value.to_string_lossy().into_owned())
        };
        assert_eq!(set("apt-get", "LC_ALL").as_deref(), Some("C"));
        assert_eq!(set("flatpak", "LC_ALL"), None);
        assert_eq!(set("flatpak", "LC_MESSAGES").as_deref(), Some("C"));
    }

    #[test]
    fn alpine_and_postmarketos_are_checked_and_updated_with_apk() {
        let platform = Platform::preset("linux-x64-alpine").unwrap();
        let said = "Installed:                                Available:\nhtop-3.4.0-r0                           <  3.4.1-r1\npy3-gobject3-3.50.0-r1                  <  3.50.1-r0\n";
        let host = FakeHost::default()
            .file("/etc/os-release", "NAME=\"postmarketOS\"\nID=postmarketos\nID_LIKE=alpine\n")
            .program("apk")
            .command("apk version -l <", 0, said)
            .file("/var/cache/apk", "");
        let report = describe(&host, &platform);
        assert_eq!(report.managers, [Manager::Apk]);
        assert!(report.note.is_empty(), "it knows how: {}", report.note);
        let found = check(&host, &report);
        let names: Vec<(&str, &str, &str)> =
            found.pending.iter().map(|p| (p.name.as_str(), p.from.as_str(), p.to.as_str())).collect();
        assert_eq!(names, [("htop", "3.4.0-r0", "3.4.1-r1"), ("py3-gobject3", "3.50.0-r1", "3.50.1-r0")]);
        assert_eq!(found.problems, [APT_NO_LISTS], "no lists fetched yet, as on a fresh postmarketOS");
        let fetched = host.file("/var/cache/apk/APKINDEX.133dc2a0.tar.gz", "");
        assert!(check(&fetched, &report).problems.is_empty());
        refresh_lists(&fetched, &report, &mut |_| {}).unwrap();
        assert_eq!(*fetched.streamed.lock().unwrap(), ["pkexec sh -c umask 022; apk update && touch /var/cache/apk"]);
        let commands = update_commands(&report);
        assert_eq!(commands[0].1, "pkexec");
        assert!(commands[0].2[2].ends_with("&& exec apk upgrade --no-interactive"), "{:?}", commands[0]);
    }

    #[test]
    fn mint_s_ignore_list_is_held_back_and_left_out_of_the_update() {
        let host = demo_host(&platform("linux-x64-debian"))
            .program("apt-get")
            .program("mintupdate")
            .command(
                "gsettings get com.linuxmint.updates blacklisted-packages",
                0,
                "['mint-y-icons', 'firefox=134.0+linuxmint1']\n",
            )
            .command(
                "apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade",
                0,
                "Inst mint-y-icons [1.8.1] (1.8.2 Mint:22.3/xia [all])\nInst firefox [133.0] (134.0+linuxmint1 Mint:22.3/xia [amd64])\nInst gdb [15.0] (15.1 Ubuntu:24.04/noble-updates [amd64])\n",
            );
        let report = describe(&host, &platform("linux-x64-debian"));
        let found = check(&host, &report);
        let names: Vec<&str> =
            found.pending.iter().filter(|p| p.manager == Manager::Apt).map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["gdb"], "what Mint's Update Manager ignores is not waiting here");
        assert!(found.held.contains(&"mint-y-icons".to_string()) && found.held.contains(&"firefox".to_string()));
        update(&host, &report, &mut |_| {}).unwrap();
        let ran =
            host.streamed.lock().unwrap().iter().find(|line| line.contains("apt-get")).cloned().unwrap_or_default();
        assert!(ran.contains("install --only-upgrade") && ran.ends_with(" sh gdb"), "{ran}");
    }

    #[test]
    fn the_demo_reads_a_package_file_s_name_from_a_windows_path_too() {
        let said =
            package_answer("dpkg-deb", &["-f", r"C:\Users\lab\Downloads\crumpet\lumen_0.19.2_amd64.deb", "Package"]);
        assert!(said.unwrap().stdout.starts_with("Package: lumen\n"));
    }

    #[test]
    fn ubuntu_says_when_a_newer_release_is_out() {
        let platform = Platform::preset("linux-x64-debian").unwrap();
        // As Ubuntu 22.04 answered in a container.
        let said = "Checking for a new Ubuntu release\nNew release '24.04.5 LTS' available.\nRun 'do-release-upgrade' to upgrade to it.\n";
        const UBUNTU: &str = "NAME=\"Ubuntu\"\nID=ubuntu\nVERSION_ID=\"22.04\"\n";
        let host = FakeHost::default()
            .file("/etc/os-release", UBUNTU)
            .program("apt-get")
            .program("do-release-upgrade")
            .command("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, "")
            .command("do-release-upgrade -c", 0, said);
        let report = describe(&host, &platform);
        assert_eq!(check(&host, &report).newer_release.as_deref(), Some("24.04.5 LTS"));
        // On what is built from Ubuntu, its tool speaks of Ubuntu's releases: not said.
        let mint = FakeHost::default()
            .file("/etc/os-release", "NAME=\"Linux Mint\"\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n")
            .program("apt-get")
            .program("do-release-upgrade")
            .command("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, "")
            .command("do-release-upgrade -c", 0, said);
        assert_eq!(check(&mint, &describe(&mint, &platform)).newer_release, None);
        // None out, the tool missing (Debian), or an answer that is not a name.
        let none = FakeHost::default()
            .file("/etc/os-release", UBUNTU)
            .program("apt-get")
            .program("do-release-upgrade")
            .command("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, "")
            .command("do-release-upgrade -c", 1, "Checking for a new Ubuntu release\nNo new release found.\n");
        assert_eq!(check(&none, &describe(&none, &platform)).newer_release, None);
        let debian = FakeHost::default().program("apt-get").command(
            "apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade",
            0,
            "",
        );
        assert_eq!(check(&debian, &describe(&debian, &platform)).newer_release, None);
        let odd = FakeHost::default()
            .file("/etc/os-release", UBUNTU)
            .program("apt-get")
            .program("do-release-upgrade")
            .command("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, "")
            .command("do-release-upgrade -c", 0, "New release '<b>$(rm)</b>' available.");
        assert_eq!(check(&odd, &describe(&odd, &platform)).newer_release, None);
    }

    #[test]
    fn firmware_is_checked_and_updated_through_fwupd() {
        // As fwupd answered for its own test device, shortened.
        let listed = r#"Idle…
{"Devices": [{"Name": "Integrated Webcam™", "DeviceId": "08d460be0f1f9f128413f816022a6439e0078018", "Version": "1.2.2", "Flags": ["updatable", "supported", "can-verify"], "Releases": [{"Version": "1.2.4", "Urgency": "medium"}]}]}"#;
        let found = parse_fwupd(listed);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].from.as_str(), found[0].to.as_str(), found[0].manager),
            ("1.2.2", "1.2.4", Manager::Firmware)
        );
        assert!(found[0].name.contains("Webcam"));
        assert!(parse_fwupd("{\"Devices\": []}").is_empty() && parse_fwupd("No updates available").is_empty());

        let platform = Platform::preset("linux-x64-arch").unwrap();
        let host = FakeHost::default()
            .program("fwupdmgr")
            .command("fwupdmgr get-updates --json --no-unreported-check", 0, listed)
            .command(
                "fwupdmgr get-devices --json --no-unreported-check",
                0,
                r#"{"Devices":[{"Flags":["updatable","needs-reboot"],"UpdateState":"needs-reboot"}]}"#,
            );
        // A device that only ever takes firmware at a restart is not one waiting.
        assert!(!firmware_waits(r#"{"Devices":[{"Flags":["updatable","needs-reboot","needs-shutdown"]}]}"#));
        assert!(!firmware_waits(r#"{"Devices":[{"Flags":["needs-reboot"],"UpdateState":"success"}]}"#));
        assert!(firmware_waits(r#"{"Devices":[{"UpdateState":4}]}"#));
        let report = describe(&host, &platform);
        assert!(report.managers.contains(&Manager::Firmware));
        let checked = check(&host, &report);
        assert_eq!(checked.pending.len(), 1);
        assert!(checked.restart_needed, "firmware written and waiting for a restart");
        assert!(Manager::Firmware.asks_for_password(), "never with nobody there");
        let commands = update_commands(&report);
        let firmware = commands.iter().find(|(manager, _, _)| *manager == Manager::Firmware).unwrap();
        assert_eq!((firmware.1, &firmware.2[..2]), ("fwupdmgr", &["update", "-y"][..]));
        // Nothing to do is not a failure (fwupd ends with 2).
        let none =
            FakeHost::default().program("fwupdmgr").command("fwupdmgr get-updates --json --no-unreported-check", 2, "");
        assert!(check(&none, &describe(&none, &platform)).problems.is_empty());
    }

    #[test]
    fn opensuse_is_checked_and_updated_with_zypper_as_a_whole_where_it_rolls() {
        // As Tumbleweed 20261202 answered in a container.
        let listed = r#"<?xml version='1.0'?>
<stream>
<message type="info">Loading repository data...</message>
<update-status version="0.6">
<update-list>
<update kind="package" name="openSUSE-build-key" edition="1.0-69.1" arch="x86_64" edition-old="1.0-68.1"><summary>The public gpg keys</summary><description>Keys &amp; more.
On two lines.</description><license/><source url="http://download.opensuse.org/update/tumbleweed/" alias="repo-update"/></update>
<update kind="patch" name="openSUSE-2026-1" edition="1"><summary>x</summary></update>
</update-list>
</update-status>
</stream>"#;
        let found = parse_zypper(listed);
        assert_eq!(found.len(), 1, "packages, not patches");
        assert_eq!(
            (found[0].name.as_str(), found[0].from.as_str(), found[0].to.as_str()),
            ("openSUSE-build-key", "1.0-68.1", "1.0-69.1")
        );
        assert!(parse_zypper("<stream><update-status><update-list/></update-status></stream>").is_empty());

        // (An rpm system; which one, the machine's own files say.)
        let platform = Platform::preset("linux-x64-fedora").unwrap();
        let tumbleweed = FakeHost::default()
            .file(
                "/etc/os-release",
                "NAME=\"openSUSE Tumbleweed\"\nID=\"opensuse-tumbleweed\"\nVERSION_ID=\"20261202\"\n",
            )
            .program("zypper")
            .program("dnf")
            .program("pkexec")
            .command("zypper --non-interactive --no-refresh -x list-updates", 0, listed);
        let report = describe(&tumbleweed, &platform);
        assert_eq!(report.managers, [Manager::Zypper], "not dnf, though it is there");
        assert!(report.rolling);
        assert_eq!(check(&tumbleweed, &report).pending.len(), 1);
        let commands = update_commands(&report);
        assert_eq!(commands[0].2[..3], ["zypper", "--non-interactive", "dist-upgrade"]);
        // A Leap release takes its updates.
        let leap = FakeHost::default()
            .file("/etc/os-release", "NAME=\"openSUSE Leap\"\nID=\"opensuse-leap\"\nVERSION_ID=\"15.6\"\n")
            .program("zypper");
        let report = describe(&leap, &platform);
        assert!(!report.rolling);
        assert_eq!(update_commands(&report)[0].2[..3], ["zypper", "--non-interactive", "update"]);
        assert!(update_one_command(&found[0]).is_none(), "only all together");
        // zypper on a Fedora (it can be installed there) does not take dnf's place.
        let fedora = FakeHost::default()
            .file("/etc/os-release", "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=44\n")
            .program("zypper")
            .program("dnf");
        assert_eq!(describe(&fedora, &platform).managers, [Manager::Dnf]);
        // It ends with 102 when it is done and wants a restart: done, not failed.
        let done = FakeHost::default()
            .file("/etc/os-release", "ID=\"opensuse-leap\"\n")
            .file("/proc/self/status", "Name:\tbilby\nUid:\t0\t0\t0\t0\n")
            .program("zypper")
            .command("zypper --non-interactive update --auto-agree-with-licenses", 102, "");
        let report = describe(&done, &platform);
        assert!(update(&done, &report, &mut |_| {}).is_ok(), "run as it is by root, and 102 is success");
        // A system Crumpet Market cannot update is still said to be one, with fwupd installed.
        let unknown = FakeHost::default().program("fwupdmgr");
        assert!(describe(&unknown, &platform).note.contains("does not know how to update"));
    }

    /// A tool that does not answer is stopped, and the check says so; one that does is
    /// read as before.
    #[cfg(unix)]
    #[test]
    fn a_tool_that_never_answers_is_stopped() {
        let quick = run_within("sh", &["-c", "echo hello"], std::time::Duration::from_secs(10)).unwrap();
        assert_eq!((quick.code, quick.stdout.trim()), (0, "hello"));
        let started = std::time::Instant::now();
        let stuck = run_within("sleep", &["30"], std::time::Duration::from_millis(300));
        assert!(matches!(stuck, Err(Error::Unsupported(_))), "{stuck:?}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "it was not waited out");
    }

    fn platform(name: &str) -> Platform {
        Platform::preset(name).unwrap()
    }

    #[test]
    fn each_tool_s_list_of_updates_is_read() {
        let pacman = parse_pacman("linux 6.11.5-1 -> 6.11.6-1\nheld 1-1 -> 2-1 [ignored]\n:: noise\n");
        assert_eq!(pacman.len(), 1, "a package the user holds back is not coming");
        assert_eq!(
            (pacman[0].name.as_str(), pacman[0].from.as_str(), pacman[0].to.as_str()),
            ("linux", "6.11.5-1", "6.11.6-1")
        );

        let apt = parse_apt(
            "Reading package lists...\nInst openssl [3.0.13-3.4] (3.0.13-3.5 Ubuntu:24.04/noble-security [amd64])\n\
             Inst libnew1 (1.2-1 Ubuntu:24.04/noble [amd64])\nConf openssl (3.0.13-3.5 Ubuntu:24.04/noble-security [amd64])\n",
        );
        assert_eq!(apt.len(), 2, "only the Inst lines are updates");
        assert_eq!((apt[0].from.as_str(), apt[0].to.as_str()), ("3.0.13-3.4", "3.0.13-3.5"));
        assert_eq!((apt[1].name.as_str(), apt[1].from.as_str(), apt[1].to.as_str()), ("libnew1", "", "1.2-1"));

        let dnf = parse_dnf(
            "\nkernel.x86_64  6.11.6-300.fc41  updates\nLast metadata expiration check\n\
             Obsoleting Packages\nold.noarch  1.0-1  updates\n",
        );
        assert_eq!(dnf.len(), 1);
        assert_eq!((dnf[0].name.as_str(), dnf[0].to.as_str()), ("kernel", "6.11.6-300.fc41"));

        // What Flatpak prints before asking to go ahead: updates, and a runtime that
        // would be installed with them, which is not something waiting.
        let flatpak = parse_flatpak(
            "Looking for updates…\n\n\n 1.\t   \torg.example.App\tstable\tu\tflathub\t< 192.5 kB\n 2.\t   \torg.example.Platform\t24.08\ti\tflathub\t< 80 MB\n 3.\t   \torg.other.Thing\tstable\tu\tfedora\t< 1 MB\n\nProceed with these changes to the user installation? [Y/n]: n\n",
        );
        assert_eq!(flatpak.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["org.example.App", "org.other.Thing"]);
        assert!(parse_flatpak("Looking for updates…\n\nNothing to update.\n").is_empty());
    }

    #[test]
    fn how_far_an_update_has_got_is_read_from_what_the_tools_print() {
        let mut progress = Progress::new(6);
        assert_eq!(progress.line("Updating through pacman…"), 0.0);
        assert_eq!(progress.line(":: Synchronizing package databases..."), 0.0);
        assert_eq!(progress.line("(2/4) checking keys in keyring"), 0.0, "not a package being put in place");
        assert!((progress.line("(2/4) upgrading linux") - 2.0 / 6.0).abs() < 0.01);
        assert!((progress.line("(4/4) upgrading zlib") - 4.0 / 6.0).abs() < 0.01);
        assert!((progress.line("Updating through Flatpak…") - 4.0 / 6.0).abs() < 0.01);
        assert!((progress.line("Updating app/org.example.App/x86_64/stable") - 4.0 / 6.0).abs() < 0.01);
        assert!((progress.line("Updating runtime/org.example.Platform/x86_64/24.08") - 5.0 / 6.0).abs() < 0.01);
        // More happened than was counted on: it never claims to be past the end.
        for _ in 0..5 {
            assert!(progress.line("Installing runtime/org.example.Extra/x86_64/1") <= 1.0);
        }
        let mut apt = Progress::new(2);
        apt.line("Updating through apt…");
        assert_eq!(apt.line("Unpacking openssl (3.0.13) over (3.0.12) ..."), 0.0);
        assert_eq!(apt.line("Setting up openssl (3.0.13) ..."), 0.5);
        let mut dnf = Progress::new(4);
        dnf.line("Updating through dnf…");
        assert_eq!(dnf.line("[2/8] Upgrading kernel-0:6.11.6-300.fc41.x86_64"), 0.25, "of the steps dnf itself counts");
        assert_eq!(Progress::new(0).line("anything"), 0.0);
    }

    #[test]
    fn storage_is_of_the_disk_the_home_folder_is_on() {
        // A system that is one image: a small read-only root, the rest on /var.
        let host = demo_host(&platform("linux-x64-fedora"))
            .var("HOME", "/var/home/me")
            .command(
                "df -Pk /var/home/me",
                0,
                "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda3 41943040 20000000 21943040 48% /var\n",
            );
        let report = describe(&host, &platform("linux-x64-fedora"));
        let storage = report.facts.iter().find(|f| f.name == "Storage").map(|f| f.value.clone());
        assert_eq!(storage.as_deref(), Some("20.9 GB free of 40.0 GB"));
    }

    #[test]
    fn a_linux_computer_is_described_from_its_own_files() {
        let host = demo_host(&platform("linux-x64-debian"));
        let report = describe(&host, &platform("linux-x64-debian"));
        assert_eq!(report.name, "Ubuntu 24.04 LTS");
        assert_eq!(report.tagline, "Linux 6.11.5-demo  ·  x86_64");
        let fact = |name: &str| report.facts.iter().find(|f| f.name == name).map(|f| f.value.as_str());
        assert_eq!(fact("Version"), Some("24.04.1 LTS (Noble Numbat)"));
        // Bazzite names the Fedora desktop it is built on in its version: not shown;
        // Fedora Kinoite itself keeps it.
        let version_of = |about: &str| {
            let host = demo_host(&platform("linux-x64-fedora")).file("/etc/os-release", about);
            let report = describe(&host, &platform("linux-x64-fedora"));
            report.facts.iter().find(|f| f.name == "Version").map(|f| f.value.clone())
        };
        assert_eq!(
            version_of("NAME=\"Bazzite\"\nID=bazzite\nID_LIKE=\"fedora\"\nVERSION=\"45.20261203 (Kinoite)\"\n")
                .as_deref(),
            Some("45.20261203")
        );
        assert_eq!(
            version_of("NAME=\"Fedora Linux\"\nID=fedora\nVERSION=\"45.20261220.0 (Kinoite)\"\n").as_deref(),
            Some("45.20261220.0 (Kinoite)")
        );
        assert_eq!(fact("Processor"), Some("8 × Example Processor 5600"));
        assert_eq!(fact("Memory"), Some("16 GB"));
        assert_eq!(fact("Storage"), Some("213 GB free of 466 GB"));
        // And measured again at each check, as an update fills the disk.
        assert_eq!(check(&host, &report).storage.as_deref(), Some("213 GB free of 466 GB"));
        assert_eq!(fact("Desktop environment"), Some("KDE (Wayland)"));
        assert_eq!(fact("Updates through"), Some("apt, Flatpak"));
        assert_eq!(report.managers, [Manager::Apt, Manager::Flatpak]);
        assert_eq!(report.handoff, None);

        // A rolling distribution says so instead of showing an empty version.
        let arch = describe(&demo_host(&platform("linux-x64-arch")), &platform("linux-x64-arch"));
        assert!(arch.facts.iter().any(|f| f.name == "Version" && f.value.starts_with("Rolling release")));
        let fedora = describe(&demo_host(&platform("linux-x64-fedora")), &platform("linux-x64-fedora"));
        assert!(fedora.facts.iter().any(|f| f.name == "Supported until" && f.value == "2025-12-15"));
    }

    #[test]
    fn updates_are_found_installed_and_then_gone() {
        // (The Fedora one also has a keyboard's firmware waiting, updated last.)
        for (preset, command, waiting) in [
            ("linux-x64-arch", &*format!("pkexec sh -c {PACMAN_UPDATE}"), 7),
            ("linux-x64-fedora", "pkexec sh -c umask 022; exec dnf -y upgrade --refresh", 7),
        ] {
            let host = demo_host(&platform(preset));
            let report = describe(&host, &platform(preset));
            let before = check(&host, &report);
            assert_eq!(before.pending.len(), waiting, "{preset}: its packages and one Flatpak app");
            let firmware = before.pending.iter().filter(|p| p.manager == Manager::Firmware).count();
            assert!(before.problems.is_empty() && !before.restart_needed);

            let mut said = Vec::new();
            update(&host, &report, &mut |line| said.push(line.to_string())).unwrap();
            let mut ran = vec![command, "flatpak update -y --noninteractive"];
            if firmware > 0 {
                ran.push("fwupdmgr update -y --no-reboot-check --no-unreported-check");
            }
            assert_eq!(*host.streamed.lock().unwrap(), ran);
            assert!(said.iter().any(|l| l.starts_with("Updating through")));
            assert_eq!(check(&host, &report).pending, [], "{preset}: nothing is waiting afterwards");
        }
    }

    #[test]
    fn one_update_is_installed_by_itself_where_the_tool_can_do_that_safely() {
        let waiting = |name: &str, manager| Pending {
            name: name.to_string(),
            from: "1".to_string(),
            to: "2".to_string(),
            manager,
            release: None,
        };
        let host = FakeHost::default().program("pkexec");
        let mut said = Vec::new();
        update_one(&host, &waiting("org.example.Paint", Manager::Flatpak), &mut |l| said.push(l.to_string())).unwrap();
        update_one(&host, &waiting("vlc", Manager::Apt), &mut |_| {}).unwrap();
        update_one(&host, &waiting("vlc", Manager::Dnf), &mut |_| {}).unwrap();
        assert_eq!(
            *host.streamed.lock().unwrap(),
            [
                "flatpak update -y --noninteractive org.example.Paint",
                "pkexec env DEBIAN_FRONTEND=noninteractive apt-get -y -o Dpkg::Options::=--force-confold install --only-upgrade vlc",
                "pkexec dnf -y upgrade vlc",
            ]
        );
        assert_eq!(said, ["Updating through Flatpak…"]);

        // pacman's packages move together, and an image has no parts: not one alone.
        let host = FakeHost::default().program("pkexec");
        for manager in [Manager::Pacman, Manager::RpmOstree] {
            assert_eq!(update_one_command(&waiting("vlc", manager)), None);
            assert!(update_one(&host, &waiting("vlc", manager), &mut |_| {}).is_err());
        }
        // Nor a name that the tool could read as something else.
        for name in ["--help", "a b", "", "x;y"] {
            assert_eq!(update_one_command(&waiting(name, Manager::Flatpak)), None, "{name:?}");
        }
        assert!(host.streamed.lock().unwrap().is_empty(), "nothing was run");

        // No way to ask for the password: said, and nothing run. A closed prompt likewise.
        let bare = FakeHost::default();
        let error = update_one(&bare, &waiting("vlc", Manager::Apt), &mut |_| {}).unwrap_err().to_string();
        assert_eq!(error, "This system has no way to ask for your password.");
        let closed = FakeHost { install_code: 126, ..FakeHost::default() }.program("pkexec");
        let error = update_one(&closed, &waiting("vlc", Manager::Apt), &mut |_| {}).unwrap_err().to_string();
        assert_eq!(error, "Nothing was changed: the password wasn't given.");
    }

    #[test]
    fn only_the_tools_with_something_waiting_are_run() {
        let host = demo_host(&platform("linux-x64-arch"));
        let report = describe(&host, &platform("linux-x64-arch"));
        let flatpak_only: Vec<Pending> =
            check(&host, &report).pending.into_iter().filter(|p| p.manager == Manager::Flatpak).collect();
        assert_eq!(flatpak_only.len(), 1);
        update_waiting(&host, &report, &flatpak_only, &mut |_| {}).unwrap();
        assert_eq!(
            *host.streamed.lock().unwrap(),
            ["flatpak update -y --noninteractive"],
            "no password prompt for pacman"
        );
    }

    #[test]
    fn apt_refreshes_and_upgrades_behind_one_password_prompt() {
        let host = demo_host(&platform("linux-x64-debian"));
        let report = describe(&host, &platform("linux-x64-debian"));
        let commands = update_commands(&report);
        assert_eq!((commands[0].1, commands[0].2[0], commands[0].2[1]), ("pkexec", "sh", "-c"));
        assert!(commands[0].2[2].contains(" update && ") && commands[0].2[2].contains("--force-confold"));
        refresh_lists(&host, &report, &mut |_| {}).unwrap();
        assert_eq!(*host.streamed.lock().unwrap(), ["pkexec apt-get update"]);
    }

    #[test]
    fn a_closed_password_prompt_and_a_failing_tool_are_told_apart() {
        let mut host = demo_host(&platform("linux-x64-arch"));
        let report = describe(&host, &platform("linux-x64-arch"));
        host.install_code = 126;
        let refused = update(&host, &report, &mut |_| {}).unwrap_err().to_string();
        assert!(refused.contains("Nothing was changed"), "{refused}");
        assert_eq!(host.streamed.lock().unwrap().len(), 1, "the next tool is not tried");
        host.install_code = 1;
        assert!(update(&host, &report, &mut |_| {}).unwrap_err().to_string().contains("pacman stopped with an error"));

        // Without a way to ask for a password nothing is attempted.
        host.programs.retain(|p| p != "pkexec");
        host.streamed.lock().unwrap().clear();
        let none = update(&host, &report, &mut |_| {}).unwrap_err().told("");
        assert_eq!(none.summary, "This system has no way to ask for your password.");
        assert!(none.detail.contains("pkexec"), "what is missing is said under it");
        assert!(host.streamed.lock().unwrap().is_empty());
    }

    #[test]
    fn a_tool_that_cannot_check_is_reported_and_the_others_still_are() {
        let host = demo_host(&platform("linux-x64-arch")).command("checkupdates", 1, "");
        let report = describe(&host, &platform("linux-x64-arch"));
        let found = check(&host, &report);
        assert_eq!(found.pending.len(), 1, "Flatpak still answered");
        assert_eq!(found.problems.len(), 1);

        // Without checkupdates or fakeroot, pacman's own lists are used and their age
        // is given; finding nothing in them is not "up to date" but a check that
        // could not be made.
        let old_lists = |listed: &str| {
            let mut host = demo_host(&platform("linux-x64-arch")).command("pacman -Qu", 0, listed);
            host.programs.retain(|p| p != "checkupdates");
            host.modified.insert("/var/lib/pacman/sync".to_string(), 1_700_000_000);
            check(&host, &report)
        };
        let found = old_lists("harbor 5.2.0-1 -> 5.3.1-1\n");
        assert_eq!((found.pending.len(), found.lists_fetched), (2, Some(1_700_000_000)));
        assert!(found.problems.is_empty());
        let found = old_lists("");
        assert_eq!(found.pending.len(), 1, "Flatpak's only");
        assert_eq!(found.problems, [PACMAN_UNCHECKED]);
    }

    #[test]
    fn what_a_pacman_install_brings_is_counted_with_its_size() {
        let arch = platform("linux-x64-arch");
        let host = demo_host(&arch).command(
            "pacman -Sp --needed --print-format %n %s -- kmines",
            0,
            "libkdegames 1048576\nkmines 524288\nkf6-kio 2097152\n",
        );
        assert_eq!(pacman_brings(&host, "kmines"), Some((2, 3_670_016)));
        assert_eq!(pacman_brings(&host, "-kmines"), None, "never passed as an option");
        assert_eq!(pacman_brings(&demo_host(&arch), "kmines"), None, "pacman could not say");
    }

    #[test]
    fn a_whole_image_system_s_room_is_measured_where_its_updates_are_written() {
        // Kinoite: `/` is the read-only image, full by design; `/sysroot` has the room.
        let df = |free_kb: u64, at: &str| {
            format!("Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/x 1 1 {free_kb} 1% {at}\n")
        };
        let image = |sysroot_free_kb: u64| {
            demo_host(&platform("linux-x64-fedora"))
                .file("/run/ostree-booted", "")
                .program("rpm-ostree")
                .command("df -Pk /", 0, &df(2_000, "/"))
                .command("df -Pk /sysroot", 0, &df(sysroot_free_kb, "/sysroot"))
        };
        let host = image(20_000_000);
        let report = describe(&host, &platform("linux-x64-fedora"));
        assert!(preflight(&host, &report, &[], true).is_ok(), "21 GB free where the image is written");
        let full = image(300_000);
        let told = preflight(&full, &report, &[], true).unwrap_err().told("");
        assert_eq!(told.summary, "Free some room before updating.");
        assert!(told.detail.starts_with("The system disk has 292 MB free"), "{}", told.detail);
        assert!(!told.detail.contains("snapper"), "{}", told.detail);
        // With snapper keeping snapshots, they are named as what may hold the room (C09).
        let snapped = image(300_000).program("snapper").file("/.snapshots/35/info.xml", "x");
        let told = preflight(&snapped, &report, &[], true).unwrap_err().told("");
        assert!(told.detail.contains("Snapshots of the system (snapper's)"), "{}", told.detail);
    }

    #[test]
    fn a_container_image_system_finds_a_newer_image_by_its_digest() {
        let status = |digest: &str| {
            format!(
                r#"{{"deployments":[{{"booted":true,"version":"45.20261203","container-image-reference":"ostree-image-signed:docker://ghcr.io/ublue-os/bazzite:stable","container-image-reference-digest":"{digest}"}}]}}"#
            )
        };
        let bazzite = |running: &str, published: &str| {
            demo_host(&platform("linux-x64-fedora"))
                .file("/run/ostree-booted", "")
                .program("rpm-ostree")
                .program("skopeo")
                .command("rpm-ostree upgrade --check", 77, "No updates available.\n")
                .command("rpm-ostree status --json", 0, &status(running))
                .command(
                    "skopeo inspect --no-tags --format {{.Digest}} docker://ghcr.io/ublue-os/bazzite:stable",
                    0,
                    published,
                )
        };
        let system = |host: &FakeHost| -> Vec<Pending> {
            let report = describe(host, &platform("linux-x64-fedora"));
            check(host, &report).pending.into_iter().filter(|p| p.manager == Manager::RpmOstree).collect()
        };
        // rpm-ostree said none; the registry has another image: that is waiting.
        let behind = bazzite("sha256:aaaa1111", "sha256:bbbb2222\n");
        let found = system(&behind);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].from.as_str()), ("The system (a newer image)", "45.20261203"));
        // The same image: truly up to date.
        assert!(system(&bazzite("sha256:aaaa1111", "sha256:aaaa1111\n")).is_empty());
        // No skopeo to ask: as rpm-ostree said.
        let mut without = bazzite("sha256:aaaa1111", "sha256:bbbb2222\n");
        without.programs.retain(|p| p != "skopeo");
        assert!(system(&without).is_empty());
        // And updating moves to it with rpm-ostree, as any other image.
        let report = describe(&behind, &platform("linux-x64-fedora"));
        update_waiting(&behind, &report, &found, &mut |_| {}).unwrap();
        assert_eq!(behind.streamed.lock().unwrap()[0], "rpm-ostree upgrade");
    }

    #[test]
    fn mint_and_debian_want_a_restart_once_a_newer_kernel_is_in_boot() {
        let boot = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let mint = "6.14.0-37-generic";
        assert!(newer_deb_kernel_installed(mint, &boot(&["vmlinuz-6.14.0-37-generic", "vmlinuz-7.0.0-44-generic"])));
        assert!(!newer_deb_kernel_installed(mint, &boot(&["vmlinuz-6.14.0-37-generic", "vmlinuz-6.8.0-31-generic"])));
        assert!(!newer_deb_kernel_installed(mint, &boot(&["vmlinuz-7.0.0-44-lowlatency", "vmlinuz", "vmlinuz.old"])));
        let debian = "6.12.117+deb13-amd64";
        assert!(newer_deb_kernel_installed(
            debian,
            &boot(&["vmlinuz-6.12.122+deb13-amd64", "initrd.img-6.12.122+deb13-amd64"])
        ));
        assert!(!newer_deb_kernel_installed(debian, &boot(&["vmlinuz-6.12.117+deb13-amd64"])));
        // Through the check, on a Mint whose update brought a kernel and left no note.
        let host = demo_host(&platform("linux-x64-debian"))
            .file("/var/lib/dpkg/status", "Package: nano\nStatus: install ok installed\n")
            .file("/proc/sys/kernel/osrelease", &format!("{mint}\n"))
            .file(&format!("/usr/lib/modules/{mint}"), "")
            .file(&format!("/boot/vmlinuz-{mint}"), "x")
            .file("/boot/vmlinuz-7.0.0-44-generic", "x");
        let report = describe(&host, &platform("linux-x64-debian"));
        assert!(check(&host, &report).restart_needed);
    }

    #[test]
    fn fedora_wants_a_restart_once_a_newer_kernel_is_installed_beside_the_running_one() {
        let installed = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let running = "6.11.5-300.fc41.x86_64";
        assert!(newer_kernel_installed(running, &installed(&[running, "6.11.6-300.fc41.x86_64"])));
        assert!(newer_kernel_installed(running, &installed(&[running, "6.11.5-301.fc41.x86_64"])));
        assert!(!newer_kernel_installed(running, &installed(&[running, "6.10.9-200.fc41.x86_64"])), "only older");
        assert!(!newer_kernel_installed(running, &installed(&[running])));
        // Through the check, on a Fedora that has just installed one.
        let host = demo_host(&platform("linux-x64-fedora"))
            .file("/etc/fedora-release", "Fedora release 41\n")
            .file("/proc/sys/kernel/osrelease", &format!("{running}\n"))
            .file(&format!("/usr/lib/modules/{running}"), "")
            .file("/usr/lib/modules/6.11.6-300.fc41.x86_64", "");
        let report = describe(&host, &platform("linux-x64-fedora"));
        assert!(check(&host, &report).restart_needed);
    }

    #[test]
    fn packages_dnf_recorded_twice_are_found_and_repaired() {
        let said =
            "package kernel-core-6.11.5-300.fc41.x86_64 is a duplicate with kernel-core-6.11.6-300.fc41.x86_64\n";
        let host = demo_host(&platform("linux-x64-fedora")).command("dnf check --duplicates", 1, said);
        let report = describe(&host, &platform("linux-x64-fedora"));
        assert_eq!(check(&host, &report).repair, Some(Repair::DnfDuplicates));
        assert!(Repair::DnfDuplicates.why().contains("recorded twice"));
        repair(&host, Repair::DnfDuplicates, &mut |_| {}).unwrap();
        assert_eq!(host.streamed.lock().unwrap()[0], "pkexec dnf remove --duplicates -y");
        // A clean check: nothing to repair.
        let clean = demo_host(&platform("linux-x64-fedora")).command("dnf check --duplicates", 0, "");
        assert_eq!(check(&clean, &report).repair, None);
    }

    #[test]
    fn a_stopped_update_says_why_in_plain_words() {
        let summary = |tool: &str, said: &str| {
            known_failure(tool, said).map(|e| e.told("").summary).unwrap_or_else(|| "none".to_string())
        };
        // A full disk, as pacman and dnf say it.
        assert_eq!(
            summary("pacman", "error: could not extract /usr/lib/x.so (Write failed)"),
            "Free some room to install the updates."
        );
        assert_eq!(
            summary("dnf", "Curl error (23): Failed writing received data to disk"),
            "Free some room to install the updates."
        );
        // The network, as dnf and pacman say it.
        assert!(summary("dnf", "Error: All mirrors were tried").contains("network could not be reached"));
        assert!(
            summary("pacman", "error: failed retrieving file 'x.pkg.tar.zst'").contains("network could not be reached")
        );
        // A conflict, with the tool's own line behind it.
        let told = known_failure(
            "pacman",
            "error: failed to commit transaction (conflicting files)\nfoo: /usr/bin/foo exists in filesystem\n",
        )
        .unwrap()
        .told("");
        assert_eq!(told.summary, "A package conflict stopped the update.");
        assert!(
            told.detail.contains("foo: /usr/bin/foo exists in filesystem")
                && told.detail.contains("Nothing was changed"),
            "{}",
            told.detail
        );
        // Anything else: its own last error line, not "code 1".
        let mut host = demo_host(&platform("linux-x64-arch"));
        host.install_code = 1;
        host.install_lines = vec!["error: something else went wrong".to_string()];
        host.tool_lines.clear();
        let report = describe(&host, &platform("linux-x64-arch"));
        let told = update(&host, &report, &mut |_| {}).unwrap_err().told("");
        assert_eq!(told.summary, "The update stopped.");
        assert!(told.detail.contains("error: something else went wrong"), "{}", told.detail);
    }

    #[test]
    fn an_update_someone_else_is_running_is_said_as_installing_not_checked_behind() {
        // dnf at work already: not asked (it would wait behind the other), and said
        // to be installing.
        let host = demo_host(&platform("linux-x64-fedora")).command("pgrep -x dnf5", 0, "4242\n");
        let report = describe(&host, &platform("linux-x64-fedora"));
        let found = check(&host, &report);
        assert!(found.installing);
        assert!(found.pending.iter().all(|p| p.manager != Manager::Dnf));
        // pacman's lock with pacman running; a lock alone is a cut, not an update.
        let arch = platform("linux-x64-arch");
        let busy = demo_host(&arch).file(PACMAN_LOCK, "").command("pgrep -x pacman", 0, "77\n");
        assert!(check(&busy, &describe(&busy, &arch)).installing);
        let left = demo_host(&arch).file(PACMAN_LOCK, "");
        let found = check(&left, &describe(&left, &arch));
        assert!(!found.installing && found.repair == Some(Repair::PacmanLock));
    }

    #[test]
    fn a_whole_image_system_can_go_back_to_its_previous_image() {
        let two =
            r#"{"deployments":[{"booted":true,"version":"45.20261219.0"},{"booted":false,"version":"45.20261201.0"}]}"#;
        let rolled =
            r#"{"deployments":[{"booted":false,"version":"45.20261201.0"},{"booted":true,"version":"45.20261219.0"}]}"#;
        let host = demo_host(&platform("linux-x64-fedora"))
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree upgrade --check", 77, "No updates available.\n")
            .command("rpm-ostree status --json", 0, two)
            .then("rpm-ostree status --json", 0, rolled);
        let report = describe(&host, &platform("linux-x64-fedora"));
        assert_eq!(check(&host, &report).rollback.as_deref(), Some("45.20261201.0"));
        roll_back(&host, &mut |_| {}).unwrap();
        assert_eq!(host.streamed.lock().unwrap()[0], "rpm-ostree rollback");
        // Afterwards the old image waits for the next start: a restart, nothing more
        // to go back to.
        let after = check(&host, &report);
        assert!(after.restart_needed && after.rollback.is_none());
        // One image only: nothing to go back to.
        let one = demo_host(&platform("linux-x64-fedora"))
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree upgrade --check", 77, "No updates available.\n")
            .command("rpm-ostree status --json", 0, r#"{"deployments":[{"booted":true,"version":"45.20261219.0"}]}"#);
        assert_eq!(check(&one, &describe(&one, &platform("linux-x64-fedora"))).rollback, None);
    }

    #[test]
    fn apt_with_no_lists_at_all_is_not_up_to_date() {
        let debian = platform("linux-x64-debian");
        let empty = demo_host(&debian).file("/var/lib/apt/lists", "").file("/var/lib/apt/lists/lock", "");
        let report = describe(&empty, &debian);
        let found = check(&empty, &report);
        assert_eq!(found.problems, [APT_NO_LISTS]);
        assert_eq!(found.lists_fetched, Some(0), "older than any: an asked check fetches them");
        let listed = empty.file("/var/lib/apt/lists/deb.debian.org_debian_dists_trixie_main_binary-amd64_Packages", "");
        assert!(check(&listed, &report).problems.is_empty());
        // Mint: its own lists fetched, its Ubuntu sources never (apt could not read
        // them): not up to date either, whatever the folder's time says.
        let sources = "Types: deb\nURIs: http://archive.ubuntu.com/ubuntu/\nSuites: zena zena-updates\nComponents: main\n\nTypes: deb\nURIs: http://archive.ubuntu.com/ubuntu/\nSuites: zena-backports\nComponents: main\nEnabled: no\n";
        let mint = listed
            .file(
                "/etc/apt/sources.list",
                "deb http://packages.linuxmint.com zena main\n# deb https://gone.example.org/apt zena main\n",
            )
            .file("/var/lib/apt/lists/packages.linuxmint.com_dists_zena_InRelease", "")
            .file("/etc/apt/sources.list.d/ubuntu.sources", sources)
            .file("/var/lib/apt/lists/archive.ubuntu.com_ubuntu_dists_zena_InRelease", "");
        assert_eq!(check(&mint, &report).problems, [APT_NO_LISTS], "zena-updates never fetched");
        let fetched = mint.file("/var/lib/apt/lists/archive.ubuntu.com_ubuntu_dists_zena-updates_Release", "");
        assert!(check(&fetched, &report).problems.is_empty(), "switched off and commented out are not looked for");
    }

    #[test]
    fn windows_is_named_by_its_build_and_a_server_by_its_own_name() {
        let windows = platform("windows-x64");
        let key = "reg query HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion /v";
        let machine = |ver: &str, kind: &str, product: &str| {
            demo_host(&windows)
                .command("cmd /C ver", 0, &format!("\nMicrosoft Windows [Version {ver}]\n"))
                .command(
                    &format!("{key} InstallationType"),
                    0,
                    &format!("\n    InstallationType    REG_SZ    {kind}\n"),
                )
                .command(&format!("{key} ProductName"), 0, &format!("\n    ProductName    REG_SZ    {product}\n"))
                .command(&format!("{key} DisplayVersion"), 0, "\n    DisplayVersion    REG_SZ    24H2\n")
        };
        // Windows 11 calls itself "Windows 10 Pro" there.
        let eleven = describe(&machine("10.0.26100.2314", "Client", "Windows 10 Pro"), &windows);
        assert_eq!(eleven.name, "Windows 11");
        assert!(eleven.facts.iter().any(|f| f.name == "Version" && f.value == "24H2 (10.0.26100.2314)"));
        assert!(eleven.note.starts_with("Windows updates itself"));
        let ten = describe(&machine("10.0.19045.5131", "Client", "Windows 10 Pro"), &windows);
        assert_eq!(ten.name, "Windows 10");
        assert!(ten.note.starts_with("Windows 10 no longer gets security updates"));
        let server = describe(&machine("10.0.26100.1742", "Server", "Windows Server 2025 Datacenter"), &windows);
        assert_eq!(server.name, "Windows Server 2025 Datacenter");
    }

    #[test]
    fn only_what_was_layered_onto_an_image_is_listed_as_removable() {
        let status =
            r#"{"deployments":[{"booted":true,"requested-packages":["htop"],"requested-local-packages":["lumen"]}]}"#;
        let host = demo_host(&platform("linux-x64-fedora"))
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree status --json", 0, status);
        assert_eq!(layered_packages(&host), ["htop", "lumen"]);
        assert!(layered_packages(&demo_host(&platform("linux-x64-fedora"))).is_empty());
        // Added with --apply-live (Bazzite): in the image the next start takes, in use
        // already, and removable now; and one taken off is not offered again.
        let live = r#"{"deployments":[{"booted":false,"requested-packages":["htop","btop"]},{"booted":true,"requested-packages":["htop","nano"]}]}"#;
        let host = demo_host(&platform("linux-x64-fedora"))
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree status --json", 0, live);
        assert_eq!(layered_packages(&host), ["htop", "btop"]);
    }

    #[test]
    fn a_password_refused_is_said_apart_from_one_not_given() {
        let summary = |code: i32| {
            let mut host = demo_host(&platform("linux-x64-arch"));
            host.install_code = code;
            let report = describe(&host, &platform("linux-x64-arch"));
            update(&host, &report, &mut |_| {}).unwrap_err().told("").summary
        };
        assert_eq!(summary(126), "Nothing was changed: the password wasn't given.");
        assert_eq!(summary(127), "Nothing was changed: the password wasn't accepted.");
    }

    #[test]
    fn updates_apt_keeps_back_are_named() {
        let debian = platform("linux-x64-debian");
        let said = "Reading package lists...\nThe following packages have been kept back:\n  firefox-esr libfoo1\n\
                    The following upgrades have been deferred due to phasing:\n  mesa-vulkan-drivers\n\
                    Inst openssl [3.0.13-1] (3.0.15-1 Debian:13/stable [amd64])\n";
        let host = demo_host(&debian).command("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, said);
        let report = describe(&host, &debian);
        let found = check(&host, &report);
        assert_eq!(found.held, ["firefox-esr", "libfoo1", "mesa-vulkan-drivers"]);
        assert!(found.pending.iter().any(|p| p.name == "openssl"));
        assert!(check(&demo_host(&debian), &report).held.is_empty());
    }

    /// A made-up computer that notes what is run on it.
    struct Noting(FakeHost, std::sync::Mutex<Vec<String>>);

    impl Host for Noting {
        fn is_this_computer(&self) -> bool {
            false
        }
        fn link(&self, path: &str) -> Option<String> {
            self.0.link(path)
        }
        fn ask_to_close(&self, pid: u32) {
            self.0.ask_to_close(pid)
        }
        fn read(&self, path: &str) -> Option<String> {
            self.0.read(path)
        }
        fn exists(&self, path: &str) -> bool {
            self.0.exists(path)
        }
        fn modified(&self, path: &str) -> Option<u64> {
            self.0.modified(path)
        }
        fn env(&self, name: &str) -> Option<String> {
            self.0.env(name)
        }
        fn has(&self, program: &str) -> bool {
            self.0.has(program)
        }
        fn run(&self, program: &str, args: &[&str]) -> Result<Output> {
            self.1.lock().unwrap().push(command_line(program, args));
            self.0.run(program, args)
        }
        fn stream(&self, program: &str, args: &[&str], line: &mut dyn FnMut(&str)) -> Result<i32> {
            self.0.stream(program, args, line)
        }
        fn list(&self, folder: &str) -> Vec<String> {
            self.0.list(folder)
        }
    }

    /// What apt would do takes it a second or two to say: asked once a check, whether it
    /// answers, fails or is not asked for updates (another at work).
    #[test]
    fn apts_simulation_is_run_once_a_check() {
        const SIMULATED: &str = "apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade";
        let debian = platform("linux-x64-debian");
        let said = "The following packages have been kept back:\n  firefox-esr\n\
                    Inst openssl [3.0.13-1] (3.0.15-1 Debian:13/stable [amd64])\n";
        let checked = |host: FakeHost| {
            let report = describe(&host, &debian);
            let host = Noting(host, Default::default());
            let found = check(&host, &report);
            let times = host.1.lock().unwrap().iter().filter(|line| *line == SIMULATED).count();
            assert_eq!(times, 1);
            found
        };
        let answered = checked(demo_host(&debian).command(SIMULATED, 0, said));
        assert_eq!(answered.held, ["firefox-esr"]);
        assert!(answered.pending.iter().any(|p| p.name == "openssl"));

        let failed = checked(demo_host(&debian).command(SIMULATED, 100, said));
        assert!(failed.held.is_empty() && !failed.problems.is_empty());
        assert!(failed.pending.iter().all(|p| p.manager != Manager::Apt));

        // Another apt at work: nothing is said to be waiting, and what is held still is.
        let lock = APT_LOCKS[0];
        let busy = demo_host(&debian)
            .command(SIMULATED, 0, said)
            .file("/proc/locks", "1: POSIX  ADVISORY  WRITE 812 08:01:131090 0 EOF\n")
            .command(&format!("stat -c %i {lock}"), 0, "131090\n")
            .command("pgrep -x apt-get", 0, "812\n");
        let busy = checked(busy);
        assert!(busy.installing && busy.pending.iter().all(|p| p.manager != Manager::Apt));
        assert_eq!(busy.held, ["firefox-esr"]);
    }

    #[test]
    fn settings_files_an_update_left_beside_the_old_ones_are_found() {
        let arch = platform("linux-x64-arch");
        let host = demo_host(&arch).command(
            "find /etc -xdev -name *.pacnew",
            1,
            "/etc/pacman.d/mirrorlist.pacnew\n/etc/locale.gen.pacnew\n",
        );
        let report = describe(&host, &arch);
        assert_eq!(check(&host, &report).pacnew, ["/etc/locale.gen.pacnew", "/etc/pacman.d/mirrorlist.pacnew"]);
        assert!(check(&demo_host(&arch), &report).pacnew.is_empty());
    }

    #[test]
    fn a_second_kernel_is_offered_where_arch_has_only_one() {
        let arch = platform("linux-x64-arch");
        let one = demo_host(&arch).file("/usr/lib/modules/6.11.5-demo/pkgbase", "linux\n");
        assert_eq!(fallback_kernel(&one, &arch), Some("linux-lts"));
        let two = demo_host(&arch)
            .file("/usr/lib/modules/6.11.5-demo/pkgbase", "linux\n")
            .file("/usr/lib/modules/6.6.60-1-lts/pkgbase", "linux-lts\n");
        assert_eq!(fallback_kernel(&two, &arch), None);
        let lts_only = demo_host(&arch).file("/usr/lib/modules/6.11.5-demo/pkgbase", "linux-lts\n");
        assert_eq!(fallback_kernel(&lts_only, &arch), Some("linux"));
        let mut cachyos = arch.clone();
        cachyos.linux.as_mut().unwrap().distro = "CachyOS Linux".to_string();
        let one = demo_host(&cachyos).file("/usr/lib/modules/6.11.5-demo/pkgbase", "linux-cachyos\n");
        assert_eq!(fallback_kernel(&one, &cachyos), Some("linux-cachyos-lts"));
        // Nothing known of its kernels, or not Arch: nothing offered.
        assert_eq!(fallback_kernel(&demo_host(&arch), &arch), None);
        let debian = platform("linux-x64-debian");
        let host = demo_host(&debian).file("/usr/lib/modules/6.11.5-demo/pkgbase", "linux\n");
        assert_eq!(fallback_kernel(&host, &debian), None);
    }

    #[test]
    fn the_last_whole_arch_update_is_read_from_pacman_s_log() {
        let log = "[2026-11-01T09:00:00+0000] [PACMAN] starting full system upgrade\n\
                   [2026-11-01T09:00:05+0000] [ALPM] transaction started\n\
                   [2026-11-01T09:03:00+0000] [ALPM] transaction completed\n\
                   [2026-12-08T16:42:33+0100] [PACMAN] starting full system upgrade\n\
                   [2026-12-08T15:43:00+0000] [ALPM] transaction started\n\
                   [2026-12-08T15:50:00+0000] [ALPM] transaction completed\n\
                   [2026-12-09T10:00:00+0000] [PACMAN] Running 'pacman -S kmines'\n";
        let host = demo_host(&platform("linux-x64-arch")).file("/var/log/pacman.log", log);
        assert_eq!(last_full_update(&host), crumpet_fetch::news::moment("2026-12-08T15:42:33+0000"));
        // One stopped (or only downloaded) since does not count: its news is still news.
        let stopped = format!("{log}[2026-12-19T08:00:00+0000] [PACMAN] starting full system upgrade\n[2026-12-19T08:00:05+0000] [ALPM] transaction started\n");
        let host = demo_host(&platform("linux-x64-arch")).file("/var/log/pacman.log", &stopped);
        assert_eq!(last_full_update(&host), crumpet_fetch::news::moment("2026-12-08T15:42:33+0000"));
        assert_eq!(last_full_update(&demo_host(&platform("linux-x64-arch"))), None);
    }

    #[test]
    fn without_checkupdates_fresh_lists_are_fetched_into_a_copy_of_pacman_s_own() {
        let report = describe(&demo_host(&platform("linux-x64-arch")), &platform("linux-x64-arch"));
        let fresh = |code: i32, listed: &str| {
            let mut host = demo_host(&platform("linux-x64-arch")).program("fakeroot").command(
                &format!("sh -c {PACMAN_FRESH_LISTS}"),
                code,
                listed,
            );
            host.programs.retain(|p| p != "checkupdates");
            check(&host, &report)
        };
        let found = fresh(0, "linux 6.11.5.arch1-1 -> 6.11.6.arch1-1\nharbor 5.2.0-1 -> 5.3.1-1\n");
        assert_eq!(found.pending.iter().filter(|p| p.manager == Manager::Pacman).count(), 2);
        assert_eq!(found.lists_fetched, None, "the lists are fresh: no age to give");
        // Nothing newer in fresh lists is truly up to date.
        let found = fresh(1, "");
        assert!(found.problems.is_empty() && found.pending.iter().all(|p| p.manager != Manager::Pacman));
        // The lists could not be fetched: said, never "up to date".
        assert_eq!(fresh(3, "").problems, [PACMAN_UNCHECKED]);
        // The system's own database is never synced into.
        let into_copy = PACMAN_FRESH_LISTS.matches("-Sy --dbpath").count()
            + PACMAN_FRESH_LISTS.matches("-Sy --disable-sandbox --dbpath").count();
        assert_eq!(PACMAN_FRESH_LISTS.matches("-Sy ").count(), into_copy);
        // pacman 7's sandbox, which fakeroot cannot give it, is asked off first.
        assert!(PACMAN_FRESH_LISTS.contains("-Sy --disable-sandbox --dbpath"));
    }

    /// The copy of pacman's lists is made in the person's own folder, for them alone:
    /// never in the temporary folder that everyone on the computer can write to.
    #[cfg(unix)]
    #[test]
    fn the_copy_of_pacman_s_lists_is_in_the_person_s_own_cache() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("crumpet-checkup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        for name in ["fakeroot", "pacman"] {
            let path = dir.join("bin").join(name);
            std::fs::write(&path, format!("#!/bin/sh\necho \"{name} $*\" >> '{}'\n", dir.join("ran").display()))
                .unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap_or_default());
        let mut command = Command::new("sh");
        command.args(["-c", PACMAN_FRESH_LISTS]).env("PATH", path).env("TMPDIR", dir.join("tmp"));
        let status = command.env("HOME", dir.join("home")).env_remove("XDG_CACHE_HOME").status().unwrap();
        let db = dir.join("home/.cache/crumpet-checkup-db");
        let mode = std::fs::metadata(&db).map(|about| about.permissions().mode() & 0o777).ok();
        let ran = std::fs::read_to_string(dir.join("ran")).unwrap_or_default();
        let shared = dir.join("tmp").exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(status.success() && !shared);
        assert_eq!(mode, Some(0o700));
        assert_eq!(ran.matches(&format!("--dbpath {}", db.display())).count(), 2, "{ran}");
    }

    #[test]
    fn a_replaced_kernel_or_the_system_s_own_note_means_a_restart() {
        let host = demo_host(&platform("linux-x64-arch"));
        let report = describe(&host, &platform("linux-x64-arch"));
        assert!(!check(&host, &report).restart_needed);
        let mut replaced = demo_host(&platform("linux-x64-arch"));
        replaced.files.remove("/usr/lib/modules/6.11.5-demo");
        assert!(check(&replaced, &report).restart_needed, "the running kernel's files are gone");
        // Gone, with only depmod's indexes left in its folder (as on Arch, retest 4).
        let left = |kept: &[&str]| {
            let mut host = demo_host(&platform("linux-x64-arch"));
            let indexes = ["modules.dep", "modules.dep.bin", "modules.alias", "modules.builtin.bin", "modules.devname"];
            for name in indexes.iter().chain(kept) {
                host = host.file(&format!("/usr/lib/modules/6.11.5-demo/{name}"), "x");
            }
            host
        };
        assert!(check(&left(&[]), &report).restart_needed, "only depmod's indexes are left");
        // Still there: the kernel's own files beside the indexes.
        for kept in ["kernel/fs/ext4.ko.zst", "modules.builtin", "modules.order"] {
            assert!(!check(&left(&[kept]), &report).restart_needed, "{kept} is the kernel's own");
        }
        let noted = demo_host(&platform("linux-x64-debian")).file("/var/run/reboot-required", "");
        assert!(check(&noted, &report).restart_needed);
    }

    #[test]
    fn image_based_systems_and_other_devices_are_left_to_their_own_updaters() {
        let host = demo_host(&platform("linux-x64-fedora")).file("/run/ostree-booted", "");
        let report = describe(&host, &platform("linux-x64-fedora"));
        assert_eq!(
            report.managers,
            [Manager::Flatpak, Manager::Firmware],
            "dnf must not be used on an image-based system"
        );
        assert!(report.note.contains("whole image") && report.note.contains("own updater"));
    }

    #[test]
    fn a_whole_image_system_is_updated_with_its_own_tool_and_then_wants_a_restart() {
        let available = "2 metadata, 0 content objects fetched; 788 B transferred in 1 seconds; 0 bytes content written\nAvailableUpdate:\n        Version: 41.20241112.0 (2024-11-12T01:02:03Z)\n         Commit: 0123abcd\n   GPGSignature: Valid signature by 0123\n           Diff: 45 upgraded, 2 added\n";
        let running = r#"{"deployments":[{"booted":true,"version":"41.20241101.0"}]}"#;
        let staged = r#"{"deployments":[{"booted":false,"staged":true,"version":"41.20241112.0"},{"booted":true,"version":"41.20241101.0"}]}"#;
        let host = demo_host(&platform("linux-x64-fedora"))
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree upgrade --check", 0, available)
            .command("rpm-ostree status --json", 0, running)
            .then("rpm-ostree status --json", 0, staged);
        let report = describe(&host, &platform("linux-x64-fedora"));
        assert_eq!(report.managers, [Manager::RpmOstree, Manager::Flatpak, Manager::Firmware], "and never dnf");
        assert!(report.note.contains("takes over"));
        let before = check(&host, &report);
        let system: Vec<&Pending> = before.pending.iter().filter(|p| p.manager == Manager::RpmOstree).collect();
        assert_eq!(system.len(), 1);
        assert_eq!(
            (system[0].name.as_str(), system[0].to.as_str()),
            ("The system (45 upgraded, 2 added)", "41.20241112.0")
        );
        assert!(!before.restart_needed);

        update_waiting(&host, &report, &before.pending, &mut |_| {}).unwrap();
        assert_eq!(
            host.streamed.lock().unwrap()[0],
            "rpm-ostree upgrade",
            "no password prompt of Crumpet Market's own"
        );
        // The new image is in place: nothing is waiting but a restart.
        let after = check(&host, &report);
        assert!(after.pending.is_empty(), "{:?}", after.pending);
        assert!(after.restart_needed);

        // Nothing newer: its own way of saying so is not an error.
        let current = demo_host(&platform("linux-x64-fedora"))
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree upgrade --check", 77, "No updates available.\n")
            .command("rpm-ostree status --json", 0, running);
        let report = describe(&current, &platform("linux-x64-fedora"));
        let found = check(&current, &report);
        assert!(found.problems.is_empty() && found.pending.iter().all(|p| p.manager != Manager::RpmOstree));
        // How far the image has come is read from what the tool prints.
        let mut progress = Progress::new(1);
        progress.line("Updating through rpm-ostree…");
        assert_eq!(progress.line("Receiving objects: 45% (120/266) 1.2 MB/s 30 MB"), 0.45);

        // And from what it tells: its steps, for the log and for the bar.
        let mut telling = demo_host(&platform("linux-x64-fedora"))
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree status --json", 0, r#"{"deployments":[{"requested-packages":["vlc"]}]}"#);
        telling.heard = vec![
            Heard::Download { bytes: 325 << 20, speed: 20 << 20 },
            Heard::Download { bytes: 345 << 20, speed: 20 << 20 },
            Heard::Begins("Staging deployment".to_string()),
        ];
        telling.install_lines = vec!["Staging deployment...done".to_string()];
        let waiting = |manager, name: &str| Pending { manager, name: name.to_string(), ..before.pending[0].clone() };
        let three = [
            waiting(Manager::RpmOstree, "The system"),
            waiting(Manager::Flatpak, "org.example.App.Locale"),
            waiting(Manager::Flatpak, "org.example.App"),
        ];
        let mut progress = Progress::of(&three);
        let (mut lines, mut bar) = (Vec::new(), Vec::new());
        update_telling(&telling, &report, &three, &mut |told| match told {
            Tell::Line(text) => {
                bar.push(progress.line(text));
                lines.push(text.to_string());
            }
            Tell::Step(step) => bar.push(progress.step(step)),
        })
        .unwrap();
        assert_eq!(
            lines[..4],
            [
                "Updating through rpm-ostree…",
                "Step 1 of 4: Downloading, 325 MB, 20.0 MB/s",
                "Step 4 of 4: Getting it ready for the next start",
                "Staging deployment...done"
            ]
        );
        assert!(bar.windows(2).all(|two| two[0] <= two[1]), "{bar:?}");
        // The image is done once Flatpak begins: it was left out of the count, which
        // said 33% with two of three in place.
        let mut progress = Progress::of(&three);
        progress.line("Updating through rpm-ostree…");
        assert!((progress.line("Updating through Flatpak…") - 0.8).abs() < 0.01);
        progress.line("Updating runtime/org.example.App.Locale/x86_64/stable");
        assert!((progress.line("Updating app/org.example.App/x86_64/stable") - 0.9).abs() < 0.01);

        let windows = describe(&demo_host(&platform("windows-x64")), &platform("windows-x64"));
        assert_eq!(windows.handoff.as_ref().map(|h| h.label), Some("Open Windows Update"));
        assert!(windows.facts.iter().any(|f| f.name == "Version" && f.value == "10.0.26100.2314"));
        assert!(windows.managers.is_empty());
        assert!(update(&demo_host(&platform("windows-x64")), &windows, &mut |_| {}).is_err());

        let mac = describe(&demo_host(&platform("macos-arm64")), &platform("macos-arm64"));
        assert_eq!(mac.name, "macOS 15.1");
        assert!(mac.facts.iter().any(|f| f.name == "Memory" && f.value == "16 GB"));
        let phone = describe(&demo_host(&platform("android-arm64")), &platform("android-arm64"));
        assert!(phone.handoff.is_none() && phone.note.contains("Settings"));
    }

    #[test]
    fn an_older_image_waiting_for_the_restart_is_going_back_not_an_update() {
        let kinoite = |json: &str| {
            demo_host(&platform("linux-x64-fedora"))
                .file("/run/ostree-booted", "")
                .program("rpm-ostree")
                .command("rpm-ostree upgrade --check", 77, "No updates available.\n")
                .command("rpm-ostree status --json", 0, json)
        };
        let back = kinoite(
            r#"{"deployments":[{"booted":false,"version":"45.20261201.0","checksum":"aa"},{"booted":true,"version":"45.20261220.0","checksum":"bb"}]}"#,
        );
        let found = check(&back, &describe(&back, &platform("linux-x64-fedora")));
        assert!(found.restart_needed && found.goes_back);
        let ahead = kinoite(
            r#"{"deployments":[{"booted":false,"staged":true,"version":"45.20261222.0","checksum":"cc"},{"booted":true,"version":"45.20261220.0","checksum":"bb"}]}"#,
        );
        let found = check(&ahead, &describe(&ahead, &platform("linux-x64-fedora")));
        assert!(found.restart_needed && !found.goes_back);
    }

    #[test]
    fn a_restart_that_did_not_take_the_new_image_in_is_said_not_asked_for_again() {
        let notes = std::env::temp_dir().join(format!("crumpet-os-restart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&notes);
        let machine = |run: &str, status: &str| {
            demo_host(&platform("linux-x64-fedora"))
                .file("/run/ostree-booted", "")
                .file("/proc/sys/kernel/random/boot_id", run)
                .program("rpm-ostree")
                .command("rpm-ostree upgrade --check", 77, "No updates available.\n")
                .command("rpm-ostree status --json", 0, status)
                .command(
                    "journalctl -b -1 -u ostree-finalize-staged.service -p err -o cat --no-pager -n 5",
                    0,
                    "error: Bootloader write config: grub2-mkconfig: No space left on device\n\n",
                )
        };
        let look = |run: &str, status: &str| {
            let host = machine(run, status);
            check_at(&host, &describe(&host, &platform("linux-x64-fedora")), &notes)
        };
        let old = r#"{"deployments":[{"booted":true,"checksum":"old"}]}"#;
        let staged =
            r#"{"deployments":[{"booted":false,"staged":true,"checksum":"new"},{"booted":true,"checksum":"old"}]}"#;
        let took = r#"{"deployments":[{"booted":true,"checksum":"new"},{"booted":false,"checksum":"old"}]}"#;

        // Waiting for a restart: asked for, and nothing has failed.
        let waiting = look("run-1", staged);
        assert!(waiting.restart_needed && waiting.restart_failed.is_none());
        assert!(look("run-1", staged).restart_failed.is_none(), "however often it is looked at");
        // Restarted, and the new image is the one running: all is well, and forgotten.
        let fine = look("run-2", took);
        assert!(!fine.restart_needed && fine.restart_failed.is_none());
        assert!(!notes.join("restart-waiting").exists());

        // Again, and this time the system came back up on the old image, the new one
        // gone: said, with the system's own reason.
        look("run-3", staged);
        let failed = look("run-4", old);
        assert_eq!(
            failed.restart_failed.as_deref(),
            Some("error: Bootloader write config: grub2-mkconfig: No space left on device")
        );
        assert!(look("run-5", old).restart_failed.is_some(), "until something changes");
        // The person has it put in place again: a new try, asked to restart as before.
        let again = look("run-5", staged);
        assert!(again.restart_needed && again.restart_failed.is_none());
        // And it fails the same way.
        assert!(look("run-6", old).restart_failed.is_some());
        // Then it takes.
        look("run-6", staged);
        assert!(look("run-7", took).restart_failed.is_none());

        // A boot loader that keeps starting the old image: the new one stays first
        // and never runs. A system that does not say "staged" is read by that.
        let stuck = r#"{"deployments":[{"booted":false,"checksum":"next"},{"booted":true,"checksum":"new"}]}"#;
        assert!(look("run-8", stuck).restart_failed.is_none());
        let after = look("run-9", stuck);
        assert!(after.restart_failed.is_some() && after.pending.iter().all(|p| p.manager != Manager::RpmOstree));
        // The system moved on some other way (another image altogether): old news.
        let other = r#"{"deployments":[{"booted":true,"checksum":"else"}]}"#;
        assert!(look("run-10", other).restart_failed.is_none());
        assert!(!notes.join("restart-waiting").exists());
        // Its kernel's files are the image's own business: never a reason to restart.
        let mut bare = machine("run-11", other);
        bare.files.remove("/usr/lib/modules/6.11.5-demo");
        assert!(!check(&bare, &describe(&bare, &platform("linux-x64-fedora"))).restart_needed);
        let _ = std::fs::remove_dir_all(&notes);
    }

    #[test]
    fn an_update_is_not_begun_where_it_would_likely_be_cut_off() {
        let arch = || demo_host(&platform("linux-x64-arch"));
        let report = describe(&arch(), &platform("linux-x64-arch"));
        // (The line and what is under it, as one text to look in.)
        let said = |host: &FakeHost, attended: bool| {
            preflight(host, &report, &[], attended).map_err(|e| {
                let told = e.told("");
                format!("{} {}", told.summary, told.detail).trim().to_string()
            })
        };
        // A desktop with nothing to say for itself: go ahead.
        assert_eq!(said(&arch(), true), Ok(Vec::new()));
        assert_eq!(power(&arch()), Power::default());

        // A laptop on its battery. A mouse's battery is not the laptop's.
        let laptop = |percent: &str, status: &str, plugged: &str| {
            arch()
                .file("/sys/class/power_supply/AC/type", "Mains\n")
                .file("/sys/class/power_supply/AC/online", plugged)
                .file("/sys/class/power_supply/BAT0/type", "Battery\n")
                .file("/sys/class/power_supply/BAT0/status", status)
                .file("/sys/class/power_supply/BAT0/capacity", percent)
                .file("/sys/class/power_supply/hidpp_battery_0/type", "Battery\n")
                .file("/sys/class/power_supply/hidpp_battery_0/scope", "Device\n")
                .file("/sys/class/power_supply/hidpp_battery_0/status", "Discharging\n")
                .file("/sys/class/power_supply/hidpp_battery_0/capacity", "5\n")
        };
        let draining = laptop("64\n", "Discharging\n", "0\n");
        assert_eq!(power(&draining), Power { on_battery: true, percent: Some(64) });
        assert!(said(&draining, false).unwrap_err().contains("not installed by themselves"), "never with nobody there");
        assert_eq!(said(&draining, true).unwrap().len(), 1, "asked for: gone ahead with, and said");
        assert!(said(&laptop("12\n", "Discharging\n", "0\n"), true).unwrap_err().contains("12%"));
        assert_eq!(said(&laptop("12\n", "Charging\n", "1\n"), false), Ok(Vec::new()), "plugged in");

        // Too little room: on the system's disk, and on a small disk of its own for
        // what starts the system. A folder on the big disk is not measured twice.
        let df = |path: &str, free_kb: u64, at: &str| {
            (
                format!("df -Pk {path}"),
                format!("Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/x 9 9 {free_kb} 50% {at}\n"),
            )
        };
        let disks = |root: u64, boot: (u64, &str)| {
            let mut host = arch();
            for (line, out) in [df("/", root, "/"), df("/var", root, "/"), df("/boot", boot.0, boot.1)] {
                host = host.command(&line, 0, &out);
            }
            host
        };
        assert_eq!(said(&disks(9_000_000, (9_000_000, "/")), true), Ok(Vec::new()));
        let full = said(&disks(300_000, (300_000, "/")), true).unwrap_err();
        assert!(full.contains("The system disk has 292 MB free, and 1024 MB is wanted"), "{full}");
        assert!(said(&disks(9_000_000, (90_000, "/boot")), true)
            .unwrap_err()
            .contains("The disk the system starts from has 87 MB free"));
        assert_eq!(said(&disks(9_000_000, (500_000, "/boot")), true), Ok(Vec::new()));
        // Firmware alone takes no room on these.
        let firmware =
            Pending { name: "x".into(), from: "1".into(), to: "2".into(), manager: Manager::Firmware, release: None };
        assert!(preflight(&disks(1, (1, "/boot")), &report, &[firmware], true).is_ok());

        // Another updater at work on the same packages: waited for, not run beside.
        let busy = arch().file("/var/lib/pacman/db.lck", "").command("pgrep -x pacman", 0, "4242\n");
        assert!(said(&busy, true).unwrap_err().contains("Another updater is running (pacman)"));
        // A lock nobody holds is what a cut-off update left: Repair's business.
        let stale = arch().file("/var/lib/pacman/db.lck", "").command("pgrep -x pacman", 1, "");
        assert_eq!(said(&stale, true).unwrap_err(), Repair::PacmanLock.why());
        assert_eq!(check(&stale, &report).repair, Some(Repair::PacmanLock));
        assert_eq!(check(&busy, &report).repair, None);
        assert_eq!(check(&arch(), &report).repair, None);
    }

    #[test]
    fn one_package_is_not_installed_ahead_of_an_arch_system_s_waiting_updates() {
        let arch = |listed: &str, code: i32| FakeHost::default().program("pacman").command("pacman -Qu", code, listed);
        assert!(lists_ahead(&arch("linux 6.11.5.arch1-1 -> 6.11.6.arch1-1\n", 0)));
        assert!(!lists_ahead(&arch("", 1)), "nothing newer in its lists");
        assert!(
            !lists_ahead(&arch("linux 6.11.5.arch1-1 -> 6.11.6.arch1-1 [ignored]\n", 0)),
            "held back by the person"
        );
        assert!(!lists_ahead(&FakeHost::default()), "not an Arch system");
    }

    /// Arch: an update with a kernel in it was cut off after mkinitcpio took the
    /// kernel's files away. Found, from the kernel's own preset; Repair is offered
    /// ahead of anything, and puts it back with the kernel named; "System updated"
    /// is never said over it. And an update is held against suspend and shutdown.
    #[test]
    fn an_arch_kernel_whose_files_are_gone_is_found_and_put_back() {
        let arch = || {
            demo_host(&platform("linux-x64-arch")).file("/usr/lib/modules/6.18.2-arch1-1/pkgbase", "linux\n").file(
                "/etc/mkinitcpio.d/linux.preset",
                "ALL_kver=\"/boot/vmlinuz-linux\"\ndefault_image=\"/boot/initramfs-linux.img\"\n",
            )
        };
        let whole = arch().file("/boot/vmlinuz-linux", "x").file("/boot/initramfs-linux.img", "x");
        assert!(arch_kernels_missing(&whole).is_empty());
        let report = describe(&whole, &platform("linux-x64-arch"));
        assert_eq!(check(&whole, &report).repair, None);
        let gone = arch().file("/boot/initramfs-linux.img", "x");
        assert_eq!(arch_kernels_missing(&gone), ["linux"]);
        assert_eq!(check(&gone, &report).repair, Some(Repair::ArchKernels));
        // Never a restart offered over it, whatever else would ask for one (A15-A20).
        let waiting = arch().file("/boot/initramfs-linux.img", "x").file("/run/reboot-required", "");
        assert!(!check(&waiting, &report).restart_needed, "no restart while the kernel's files are missing");
        // A 0-byte image, as a full disk leaves it, or an empty preset: not whole.
        assert_eq!(
            arch_kernels_missing(&arch().file("/boot/vmlinuz-linux", "x").file("/boot/initramfs-linux.img", "")),
            ["linux"]
        );
        let emptied = demo_host(&platform("linux-x64-arch"))
            .file("/usr/lib/modules/6.18.2-arch1-1/pkgbase", "linux\n")
            .file("/etc/mkinitcpio.d/linux.preset", "")
            .file("/boot/vmlinuz-linux", "x")
            .file("/boot/initramfs-linux.img", "x");
        assert_eq!(arch_kernels_missing(&emptied), ["linux"]);
        // A kernel whose modules no longer name it, its record all that is left: still
        // a kernel, missing, and in the groups (so Repair puts it back by itself).
        let lost = whole_log("").file("/var/lib/pacman/local/linux-lts-6.12.60-1/mtree", "x");
        assert_eq!(arch_kernels_missing(&lost), ["linux-lts"]);
        assert!(kernel_groups(&lost).iter().any(|group| group[0] == "linux-lts"));
        assert!(Repair::ArchKernels.why().starts_with("Your computer may not start"));
        repair(&gone, Repair::ArchKernels, &mut |_| {}).unwrap();
        let ran = gone.streamed.lock().unwrap()[0].clone();
        assert!(ran.starts_with("pkexec sh -c umask 022; "), "{ran}");
        assert!(ran.contains("mkinitcpio -P") && ran.ends_with(" sh linux --"), "the kernel groups after it: {ran}");
        // pacman's log: begun and never completed is an update that stopped.
        let stopped = whole_log("[2026-12-19T10:00:00+0000] [ALPM] transaction started\n[2026-12-19T10:00:05+0000] [ALPM] upgraded zlib (1.3-1 -> 1.3.1-1)\n");
        assert!(pacman_unfinished(&stopped));
        assert_eq!(check(&stopped, &report).repair, Some(Repair::PacmanUnfinished));
        let done = whole_log("[ALPM] transaction started\n[ALPM] transaction completed\n");
        assert!(!pacman_unfinished(&done));
        // The update is held against suspend and shutdown where systemd is.
        let held =
            arch().file("/boot/vmlinuz-linux", "x").file("/boot/initramfs-linux.img", "x").program("systemd-inhibit");
        let report = describe(&held, &platform("linux-x64-arch"));
        let _ = update(&held, &report, &mut |_| {});
        let ran = held.streamed.lock().unwrap().clone();
        assert!(
            ran.iter().any(|line| line.starts_with("systemd-inhibit --what=shutdown:sleep:idle --mode=block")),
            "{ran:?}"
        );
        // Outside a desktop session polkit refuses it: the update goes ahead without,
        // and the log says why.
        let refused = arch()
            .file("/boot/vmlinuz-linux", "x")
            .file("/boot/initramfs-linux.img", "x")
            .program("systemd-inhibit")
            .failing(
                "systemd-inhibit --what=shutdown:sleep:idle --mode=block --who=Crumpet Market --why=Updating the system true",
                1,
                "Failed to inhibit: Interactive authentication required.\n",
            );
        let mut said = Vec::new();
        let _ = update(&refused, &report, &mut |line| said.push(line.to_string()));
        let ran = refused.streamed.lock().unwrap().clone();
        assert!(!ran.is_empty() && ran.iter().all(|line| !line.starts_with("systemd-inhibit")), "{ran:?}");
        assert!(
            said.iter().any(|line| line
                .ends_with("held off during this update: Failed to inhibit: Interactive authentication required.")),
            "{said:?}"
        );
        // And a stopped one is said as that, with Repair.
        let told = crate::said::stopped_partway("error: failed to commit transaction (conflicting files)").told("");
        assert_eq!(told.summary, "The update stopped partway.");
        assert_eq!(told.action, crumpet_fetch::told::Action::Repair);
        assert!(crate::said::kernel_files_missing().told("").summary.starts_with("Your computer may not start"));
    }

    fn whole_log(log: &str) -> FakeHost {
        demo_host(&platform("linux-x64-arch"))
            .file("/usr/lib/modules/6.18.2-arch1-1/pkgbase", "linux\n")
            .file("/boot/vmlinuz-linux", "x")
            .file("/boot/initramfs-linux.img", "x")
            .file("/var/log/pacman.log", log)
    }

    /// Stand-ins for dpkg, dpkg-query and apt-get, over a folder of package states
    /// (`$STATE/<package>` holds "<flag> <status>"), that answer as the real ones did on
    /// Ubuntu 26.04, Mint 22.3 and Debian 13 after a power cut: `--configure` cannot
    /// finish a half-installed package, nor a kernel's modules package while the kernel
    /// is not installed; `-f install` fetches the kernel but does not mend a
    /// half-installed package; a reinstall is refused while anything is unmet, and
    /// for what cannot be downloaded (`$STATE.gone`).
    #[cfg(unix)]
    const FAKE_DPKG: [(&str, &str); 4] = [
        (
            "fake-configure",
            r#"#!/bin/sh
fail=0
kernel=0
for f in "$STATE"/linux-image-*; do [ -f "$f" ] && [ "$(cat "$f")" = "ok installed" ] && kernel=1; done
for f in "$STATE"/*; do
  p=$(basename "$f"); s=$(cat "$f")
  case "$s" in
    "reinstreq half-installed")
      printf "dpkg: error processing package %s (--configure):\n package %s is not ready for configuration\n cannot configure (current status 'half-installed')\n" "$p" "$p"; fail=1 ;;
    "ok unpacked")
      case "$p" in linux-main-modules-*) if [ $kernel = 0 ]; then
        printf "dpkg: dependency problems prevent configuration of %s:\n %s depends on linux-image-7.0.0-44-generic; however:\n  Package linux-image-7.0.0-44-generic is not installed.\n" "$p" "$p"; fail=1; continue; fi ;; esac
      echo "Setting up $p ..."; echo "ok installed" > "$f" ;;
  esac
done
[ $fail = 0 ] || echo "Errors were encountered while processing:"
exit $fail
"#,
        ),
        (
            "dpkg",
            r#"#!/bin/sh
case "$1" in
  --configure) echo configure >> "$STATE.calls"; exec fake-configure ;;
  --audit) for f in "$STATE"/*; do case "$(cat "$f")" in "ok installed"|"ok not-installed") ;; *) echo "The following packages are only half installed: $(basename "$f")";; esac; done ;;
esac
"#,
        ),
        (
            "dpkg-query",
            r#"#!/bin/sh
shift; shift
if [ $# -eq 0 ]; then set -- $(ls "$STATE"); fi
for p in "$@"; do [ -f "$STATE/$p" ] && echo "$p $(cat "$STATE/$p")"; done
exit 0
"#,
        ),
        (
            "apt-get",
            r#"#!/bin/sh
echo "apt-get $*" >> "$STATE.calls"
unmet() { for f in "$STATE"/linux-main-modules-*; do [ -f "$f" ] || continue; for k in "$STATE"/linux-image-*; do [ "$(cat "$k")" = "ok installed" ] && return 1; done; return 0; done; return 1; }
case " $* " in
  *" check "*) unmet && exit 100; exit 0 ;;
  *" --reinstall "*)
    if unmet; then echo "E: Unmet dependencies. Try 'apt --fix-broken install' with no packages (or specify a solution)."; exit 100; fi
    names=$(echo "$*" | sed 's/.* -- //')
    for p in $names; do grep -qx "$p" "$STATE.gone" 2>/dev/null && { echo "E: Reinstallation of $p is not possible, it cannot be downloaded."; exit 100; }; done
    for p in $names; do echo "Setting up $p ..."; echo "ok installed" > "$STATE/$p"; done; exit 0 ;;
  *" -f install "*)
    for k in "$STATE"/linux-image-*; do [ -f "$k" ] && [ "$(cat "$k")" = "ok not-installed" ] && { echo "Setting up $(basename "$k") ..."; echo "ok installed" > "$k"; }; done
    fake-configure || exit 100 ;;
esac
"#,
        ),
    ];

    /// Run Debian's repair script against the stand-ins above, from these package
    /// states. What it printed, its exit code, the states after, and the calls made.
    #[cfg(unix)]
    fn run_dpkg_repair(
        tag: &str,
        states: &[(&str, &str)],
        gone: &[&str],
    ) -> (String, i32, Vec<(String, String)>, String) {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("crumpet-dpkg-repair-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (bin, state) = (root.join("bin"), root.join("state"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        for (name, text) in FAKE_DPKG {
            let file = bin.join(name);
            std::fs::write(&file, text).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        for (package, now) in states {
            std::fs::write(state.join(package), format!("{now}\n")).unwrap();
        }
        let lines: String = gone.iter().map(|p| format!("{p}\n")).collect();
        std::fs::write(root.join("state.gone"), lines).unwrap();
        let (_, args) = Repair::Dpkg.command();
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
        let out = std::process::Command::new(args[0])
            .args(&args[1..])
            .arg("sh")
            .env("PATH", path)
            .env("STATE", &state)
            .output()
            .unwrap();
        let mut after: Vec<(String, String)> = std::fs::read_dir(&state)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let now = std::fs::read_to_string(entry.path()).unwrap().trim().to_string();
                (entry.file_name().to_string_lossy().into_owned(), now)
            })
            .collect();
        after.sort();
        let calls = std::fs::read_to_string(root.join("state.calls")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&root);
        (String::from_utf8_lossy(&out.stdout).into_owned(), out.status.code().unwrap_or(-1), after, calls)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn what_a_killed_store_left_in_the_temporary_folder_is_taken_away() {
        let folder = std::env::temp_dir().join(format!("crumpet-sweep-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mine = format!("crumpet-run-{}-0.log", std::process::id());
        for name in ["crumpet-run-1411-0.log", "crumpet-run-2000-3.log", "crumpet-run-1411-x.txt", "notes.log", &mine] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        sweep_run_files(&folder, &|pid| pid == 2000);
        let mut left: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        let _ = std::fs::remove_dir_all(&folder);
        let mut wanted = vec![
            "crumpet-run-1411-x.txt".to_string(),
            "crumpet-run-2000-3.log".to_string(),
            "notes.log".to_string(),
            mine,
        ];
        wanted.sort();
        assert_eq!(left, wanted, "only the one of a store that is not running");
    }

    #[cfg(unix)]
    #[test]
    fn repair_mends_a_power_cut_while_a_kernel_or_a_library_was_unpacked() {
        // Ubuntu and Mint: cut while the kernel's modules were unpacked. The kernel
        // itself never came; what depends on it waits; the modules are half there.
        let kernel = [
            ("gdb", "ok unpacked"),
            ("linux-image-7.0.0-44-generic", "ok not-installed"),
            ("linux-main-modules-zfs-7.0.0-44-generic", "ok unpacked"),
            ("linux-modules-7.0.0-44-generic", "reinstreq half-installed"),
        ];
        let (said, code, after, calls) = run_dpkg_repair("kernel", &kernel, &[]);
        assert_eq!(code, 0, "{said}\n{calls}");
        assert!(after.iter().all(|(_, now)| now == "ok installed"), "{after:?}\n{said}");
        // -f install was given no names, and ran although --configure had failed
        // first; the reinstall came after it, so apt did not refuse it.
        assert!(calls.contains("-f install\n"), "{calls}");
        assert!(calls.contains("install --reinstall -- linux-modules-7.0.0-44-generic\n"), "{calls}");
        assert!(!said.contains("Unmet dependencies"), "{said}");

        // Debian: cut while a library was unpacked (and a full disk, freed since, the
        // same): `-f install` alone failed "not ready for configuration".
        let library = [("libzstd1:amd64", "reinstreq half-installed"), ("zstd", "ok unpacked")];
        let (said, code, after, calls) = run_dpkg_repair("library", &library, &[]);
        assert_eq!(code, 0, "{said}\n{calls}");
        assert!(after.iter().all(|(_, now)| now == "ok installed"), "{after:?}");

        // What cannot be put right is tried three rounds, every step each time, and
        // ends with the code that says so (not apt's own 100).
        let (said, code, after, calls) = run_dpkg_repair("gone", &library, &["libzstd1:amd64"]);
        assert_eq!(code, DPKG_NOT_SOUND, "{said}");
        assert_eq!(calls.matches("configure\n").count(), 6, "{calls}");
        assert_eq!(calls.matches("-f install\n").count(), 3, "{calls}");
        assert!(after.contains(&("libzstd1:amd64".to_string(), "reinstreq half-installed".to_string())));
    }

    #[test]
    fn what_a_cut_off_update_left_is_found_and_put_right() {
        // Debian: dpkg's own note of what it was in the middle of.
        let debian = || demo_host(&platform("linux-x64-debian"));
        let report = describe(&debian(), &platform("linux-x64-debian"));
        assert_eq!(check(&debian(), &report).repair, None);
        let cut = debian().file("/var/lib/dpkg/updates/0003", "Package: libc6\n").failing(
            "apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade",
            100,
            "E: dpkg was interrupted, you must manually run 'sudo dpkg --configure -a' to correct the problem.\n",
        );
        let found = check(&cut, &report);
        assert_eq!(found.repair, Some(Repair::Dpkg));
        assert_eq!(found.problems, ["An earlier update did not finish."], "in words, not a code");
        // dpkg's own list of packages says what was left part way, which anybody may
        // read (`dpkg --audit`, run as the person, only says it may not look).
        let status = "Package: nano\nStatus: install ok installed\n\nPackage: openssl\nStatus: install reinstreq half-installed\n\nPackage: lightdm\nStatus: install ok unpacked\n";
        let left = debian().file("/var/lib/dpkg/status", status);
        assert_eq!(dpkg_left(&left), (vec!["openssl".to_string()], vec!["lightdm".to_string()]));
        assert_eq!(check(&left, &report).repair, Some(Repair::Dpkg));
        // Repair installs again what dpkg cannot finish, named as arguments of their own.
        repair(&left, Repair::Dpkg, &mut |_| {}).unwrap();
        let ran = left.streamed.lock().unwrap()[0].clone();
        assert!(ran.starts_with("pkexec sh -c set -f; "), "{ran}");
        assert!(ran.ends_with(" sh openssl"), "{ran}");
        repair(&cut, Repair::Dpkg, &mut |_| {}).unwrap();
        let ran = cut.streamed.lock().unwrap()[0].clone();
        assert!(ran.ends_with("done"), "nothing to install again: nothing named: {ran}");
        // What dpkg was unpacking when the power went is often marked only in its
        // journal, over the status file: read there too.
        let journal = debian()
            .file("/var/lib/dpkg/status", status)
            .file("/var/lib/dpkg/updates/0004", "Package: lightdm\nStatus: install ok installed\n")
            .file("/var/lib/dpkg/updates/0005", "Package: linux-modules-7.0.0-48-generic\nStatus: install reinstreq half-installed\nArchitecture: amd64\n")
            .file("/var/lib/dpkg/updates/tmp.i", "Package: nano\nStatus: install reinstreq half-installed\n");
        assert_eq!(
            dpkg_left(&journal),
            (vec!["openssl".to_string(), "linux-modules-7.0.0-48-generic".to_string()], Vec::new())
        );
        let mut unsound = debian();
        unsound.install_code = DPKG_NOT_SOUND;
        let said = repair(&unsound, Repair::Dpkg, &mut |_| {}).unwrap_err().to_string();
        assert!(said.contains("did not put it right"), "{said}");
        // The idle unattended-upgrades service is not an updater at work; holding
        // dpkg's lock, it is.
        let idle = debian().command("pgrep -x unattended-upgr", 0, "812\n");
        assert!(!apt_lock_held(&idle));
        let working = debian()
            .command("pgrep -x unattended-upgr", 0, "812\n")
            .file("/proc/locks", "1: POSIX  ADVISORY  WRITE 812 08:01:131090 0 EOF\n")
            .command("stat -c %i /var/lib/dpkg/lock-frontend", 0, "131090\n");
        assert!(apt_lock_held(&working));
        // An apt that stopped on a file two packages have is said with that line.
        let said = "Unpacking crumpet-demo-tool (2.0) ...\ndpkg: error processing archive /var/cache/apt/archives/crumpet-demo-tool_2.0_all.deb (--unpack):\n trying to overwrite '/usr/bin/nano', which is also in package nano 8.4-1\nE: Sub-process /usr/bin/dpkg returned an error code (1)";
        assert!(apt_cause(said).starts_with("dpkg: error processing archive"), "{}", apt_cause(said));
        assert!(
            apt_cause(said)
                .ends_with("(--unpack): trying to overwrite '/usr/bin/nano', which is also in package nano 8.4-1"),
            "the line under it, which says what: {}",
            apt_cause(said)
        );
        let told = crate::said::left_half_installed(4, &apt_cause(said)).told("");
        assert_eq!(told.summary, "4 updates were left half-installed.");
        assert_eq!(told.action, crumpet_fetch::told::Action::Repair);
        // A source that cannot be read is named by its file, found among the
        // system's sources (apt does not say it), and can be switched off: that
        // stanza alone, with one password.
        let broken = "Hit:1 http://packages.linuxmint.com zena InRelease\nErr:6 http://archive.ubuntu.com/ubuntu zena Release\n  404  Not Found [IP: 185.125.190.83 80]\nE: The repository 'http://archive.ubuntu.com/ubuntu zena Release' does not have a Release file.";
        let sources = "Types: deb\nURIs: http://archive.ubuntu.com/ubuntu/\nSuites: zena\nComponents: main\n\nTypes: deb\nURIs: http://archive.ubuntu.com/ubuntu/\nSuites: noble\nComponents: main\n";
        let mint = debian().file("/etc/apt/sources.list.d/ubuntu.sources", sources);
        let told = apt_source_broken(&mint, broken).unwrap().told("");
        let crumpet_fetch::told::Action::SwitchOffSource(off) = told.action.clone() else { panic!("{told:?}") };
        assert_eq!(off, "/etc/apt/sources.list.d/ubuntu.sources http://archive.ubuntu.com/ubuntu zena");
        assert!(
            told.detail.contains("http://archive.ubuntu.com/ubuntu zena (/etc/apt/sources.list.d/ubuntu.sources)"),
            "{}",
            told.detail
        );
        assert!(!told.detail.contains("linuxmint"), "{}", told.detail);
        switch_off_source(&mint, &off).unwrap();
        let ran = mint.streamed.lock().unwrap()[0].clone();
        assert!(ran.starts_with("pkexec sh -c while "), "{ran}");
        assert!(ran.contains(" sh write /etc/apt/sources.list.d/ubuntu.sources Types: deb"), "{ran}");
        assert_eq!(ran.matches("Enabled: no").count(), 1, "{ran}");
        // Where no file declares it, it is named by what apt said, with nothing to
        // switch off.
        let told = apt_source_broken(&debian(), broken).unwrap().told("");
        assert_eq!(told.action, crumpet_fetch::told::Action::None);
        assert!(told.detail.contains("The source: http://archive.ubuntu.com/ubuntu zena."), "{}", told.detail);
        assert!(switch_off_source(&debian(), "/etc/shadow *").is_err());
        // A closed prompt is told from a repair that failed.
        let mut refused = debian();
        refused.install_code = 126;
        assert!(repair(&refused, Repair::Dpkg, &mut |_| {}).unwrap_err().to_string().contains("Nothing was changed"));
        refused.install_code = 2;
        assert!(repair(&refused, Repair::Dpkg, &mut |_| {}).unwrap_err().to_string().contains("repair stopped"));
        // The update itself waits two minutes for another apt before giving up.
        assert_eq!(update_commands(&report)[0].2[2].matches("DPkg::Lock::Timeout=120").count(), 2);
        assert!(update_commands(&report)[0].2[2].ends_with("[ $code -eq 0 ] || apt-get clean; exit $code"));

        // Fedora: a database that cannot be read.
        let fedora = demo_host(&platform("linux-x64-fedora")).failing(
            "dnf -q check-update",
            1,
            "error: rpmdb: BDB0113 Thread died\nError: Failed to open rpmdb: cannot open Packages database\n",
        );
        let report = describe(&fedora, &platform("linux-x64-fedora"));
        assert_eq!(check(&fedora, &report).repair, Some(Repair::Rpmdb));
        assert_eq!(Repair::Rpmdb.command(), ("pkexec", vec!["rpm", "--rebuilddb"]));

        // What a failing updater said of itself is what is told.
        let mut arch = demo_host(&platform("linux-x64-arch"));
        let report = describe(&arch, &platform("linux-x64-arch"));
        arch.tool_lines.clear();
        arch.install_code = 1;
        arch.install_lines = vec!["error: failed to synchronize all databases (unable to lock database)".into()];
        assert!(update(&arch, &report, &mut |_| {}).unwrap_err().to_string().contains("pacman is busy"));
        arch.install_lines =
            vec!["error: Partition / too full: 1000 blocks needed".into(), "error: not enough free disk space".into()];
        let full = update(&arch, &report, &mut |_| {}).unwrap_err().told("");
        assert_eq!(full.summary, "Free some room to install the updates.");
        assert_eq!(full.action, crumpet_fetch::told::Action::FreeRoom);
        arch.install_lines = vec!["error: failed retrieving file 'core.db' : Could not resolve host: mirror".into()];
        assert!(update(&arch, &report, &mut |_| {}).unwrap_err().to_string().contains("network"));
        arch.install_lines = vec!["something nobody has seen before".into()];
        assert!(update(&arch, &report, &mut |_| {})
            .unwrap_err()
            .to_string()
            .contains("stopped with an error (code 1)"));
    }

    /// What a running tool prints is read from a file as it grows, both what it says
    /// and what it complains of, to its last unfinished line; and the folder it is
    /// asked about is listed.
    #[cfg(unix)]
    #[test]
    fn a_tool_is_followed_through_a_file_and_runs_in_a_group_of_its_own() {
        let mut lines = Vec::new();
        let script = "echo one; echo two >&2; sleep 0.2; ps -o pgid= -p $$ | tr -d ' '; echo $$; printf last; exit 3";
        let code = RealHost.stream("sh", &["-c", script], &mut |line| lines.push(line.to_string())).unwrap();
        assert_eq!(code, 3);
        assert_eq!((lines[0].as_str(), lines[1].as_str(), lines[4].as_str()), ("one", "two", "last"), "{lines:?}");
        assert_eq!(lines[2], lines[3], "it leads a group of its own: nothing sent to the store's reaches it");
        assert!(RealHost.stream("no-such-program-here", &[], &mut |_| {}).is_err());
        let left: Vec<String> = RealHost
            .list(&std::env::temp_dir().display().to_string())
            .into_iter()
            // (Its own are `.log`: other tests of this run have programs going too.)
            .filter(|name| name.starts_with(&format!("crumpet-run-{}-", std::process::id())) && name.ends_with(".log"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        assert!(RealHost.list("/no/such/folder").is_empty());
    }

    #[test]
    fn a_new_release_of_a_whole_image_system_is_offered_and_moved_to() {
        let about = "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=44\nVARIANT=\"Kinoite\"\nVARIANT_ID=kinoite\n";
        let list = r#"[{"version":"44","variant":"Kinoite"},{"version":"45","variant":"Kinoite"},
            {"version":"46 Beta","variant":"Kinoite"},{"version":"47","variant":"Server"}]"#;
        let curl = format!("curl -fsSL --max-time 20 {FEDORA_RELEASES}");
        let machine = |status: &str| {
            demo_host(&platform("linux-x64-fedora"))
                .file("/run/ostree-booted", "")
                .file("/etc/os-release", about)
                .program("rpm-ostree")
                .program("curl")
                .program("ostree")
                .command("rpm-ostree upgrade --check", 77, "No updates available.\n")
                .command("rpm-ostree status --json", 0, status)
                .command(&curl, 0, list)
        };
        let system = |host: &FakeHost| -> Vec<Pending> {
            let report = describe(host, &platform("linux-x64-fedora"));
            check(host, &report).pending.into_iter().filter(|p| p.manager == Manager::RpmOstree).collect()
        };

        // Nothing newer within 44, but 45 is out: that is what is waiting. Not the beta
        // of 46, and not a 47 that only another flavour has.
        let branch = r#"{"deployments":[{"booted":true,"origin":"fedora:fedora/44/x86_64/kinoite"}]}"#;
        let host = machine(branch).command("ostree remote refs fedora", 0, "fedora:fedora/45/x86_64/kinoite\n");
        let found = system(&host);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].name.as_str(), found[0].from.as_str(), found[0].to.as_str()),
            ("Fedora Kinoite 45", "44", "45")
        );
        let report = describe(&host, &platform("linux-x64-fedora"));
        update_waiting(&host, &report, &found, &mut |_| {}).unwrap();
        assert_eq!(host.streamed.lock().unwrap()[0], "rpm-ostree rebase fedora:fedora/45/x86_64/kinoite");

        // Announced, but not yet where this system gets its images: not offered.
        assert!(system(&machine(branch).command("ostree remote refs fedora", 0, "fedora:fedora/44/x86_64/kinoite\n"))
            .is_empty());

        // A system that follows a container image moves to the next one's tag.
        let image = r#"{"deployments":[{"booted":true,"container-image-reference":"ostree-image-signed:docker://quay.io/fedora/fedora-kinoite:44"}]}"#;
        assert_eq!(
            system(&machine(image))[0].release.as_deref(),
            Some("ostree-image-signed:docker://quay.io/fedora/fedora-kinoite:45")
        );

        // Still being moved to (started before Crumpet Market was closed, say): it is being
        // installed, not waiting, and asking again is not offered.
        let busy = r#"{"transaction":["rebase","client","/run/x"],"deployments":[{"booted":true,"origin":"fedora:fedora/44/x86_64/kinoite"}]}"#;
        let host = machine(busy);
        let found = check(&host, &describe(&host, &platform("linux-x64-fedora")));
        assert!(found.installing && found.problems.is_empty());
        assert!(found.pending.iter().all(|p| p.manager != Manager::RpmOstree));
        let host = machine(branch);
        assert!(!check(&host, &describe(&host, &platform("linux-x64-fedora"))).installing);

        // One that follows somebody else's "stable" is left to them, and so is one
        // already on the newest.
        let other = r#"{"deployments":[{"booted":true,"container-image-reference":"ostree-image-signed:docker://ghcr.io/example/desk:stable"}]}"#;
        assert!(system(&machine(other)).is_empty());
        let newest = r#"{"deployments":[{"booted":true,"origin":"fedora:fedora/45/x86_64/kinoite"}]}"#;
        assert!(system(&machine(newest).file("/etc/os-release", &about.replace("=44", "=45"))).is_empty());
    }

    #[test]
    fn an_arch_update_stops_before_installing_when_the_room_went_while_downloading() {
        // The script's own code: said with the disk and the figures, and FreeRoom.
        let mut host = demo_host(&platform("linux-x64-arch"));
        host.install_code = ROOM_DROPPED;
        let host = host.command(
            "df -Pk /",
            0,
            "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/demo 40000000 39700000 307200 99% /\n",
        );
        let report = describe(&host, &platform("linux-x64-arch"));
        let told = update(&host, &report, &mut |_| {}).unwrap_err().told("");
        assert_eq!(told.summary, "Free some room to finish updating.");
        assert!(
            told.detail.starts_with("The system disk now has 300 MB free, and 512 MB is wanted."),
            "{}",
            told.detail
        );
        assert!(told.detail.contains("nothing was changed yet"));
        assert_eq!(told.action, crumpet_fetch::told::Action::FreeRoom);
        // Once the kernels' turn had begun, it is not said that nothing changed (A06).
        let mut part = demo_host(&platform("linux-x64-arch"));
        part.install_code = ROOM_WENT_PART;
        let told = update(&part, &report, &mut |_| {}).unwrap_err().told("");
        assert!(
            told.detail.contains("Some of the updates are installed") && !told.detail.contains("nothing was changed")
        );
        // A /boot of its own that ran short is named as that.
        let mut host = demo_host(&platform("linux-x64-arch"));
        host.install_code = ROOM_DROPPED;
        let host = host.command(
            "df -Pk /boot",
            0,
            "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/boot 1000000 960000 40960 96% /boot\n",
        );
        let told = update(&host, &report, &mut |_| {}).unwrap_err().told("");
        assert!(told.detail.starts_with("The disk the system starts from now has 40 MB free, and 150 MB is wanted."));
        assert!(
            PACMAN_UPDATE.contains(&format!("-ge {ROOM_TO_INSTALL} "))
                && PACMAN_UPDATE.contains(&format!("-ge {ROOM_FOR_BOOT} "))
        );
    }

    /// A made-up root for the Arch scripts (`CRUMPET_TEST_ROOT`), with stand-in tools on
    /// PATH: `pacman` notes each call ("|" between its words) and does what `act` says;
    /// `df` gives `free_kb`; `bsdtar` lists an archive's paths; `limine-mkinitcpio`
    /// stands for the layout's own regenerator. Runs `script` with `args`; gives its
    /// code and pacman's calls.
    #[cfg(unix)]
    fn arch_root(tag: &str, files: &[&str], free_kb: u64, act: &str, script: &str, args: &[&str]) -> (i32, String) {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("crumpet-archroot-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (root, bin, log) = (dir.join("root"), dir.join("bin"), dir.join("calls"));
        std::fs::create_dir_all(&bin).unwrap();
        for file in files {
            let (path, text) = file.split_once('=').unwrap_or((file, ""));
            let path = root.join(path.trim_start_matches('/'));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        }
        let tools = [
            ("pacman", format!("#!/bin/sh\nfor a in \"$@\"; do printf '%s|' \"$a\"; done >> '{log}'; echo >> '{log}'\n{act}\nexit 0\n", log = log.display())),
            ("df", format!("#!/bin/sh\necho 'Filesystem 1024-blocks Used Available Capacity Mounted on'\necho \"/dev/r 1 1 {free_kb} 1% /\"\n")),
            ("bsdtar", "#!/bin/sh\nprintf '.PKGINFO\\n.MTREE\\nusr/\\nusr/bin/foo\\nusr/share/foo/a b.txt\\n'\n".to_string()),
            ("limine-mkinitcpio", format!("#!/bin/sh\necho limine-mkinitcpio >> '{}'\n", log.display())),
            // (Its own, not the computer's: macOS has none, and the script asks for it.)
            ("grub-mkconfig", format!("#!/bin/sh\necho grub-mkconfig >> '{}'\n", log.display())),
            ("pgrep", "#!/bin/sh\nexit 1\n".to_string()),
            // (An mtree here is plain text: "gzip -dc" reads it as it is.)
            ("gzip", "#!/bin/sh\nshift\ncat \"$1\"\n".to_string()),
        ];
        for (name, text) in tools {
            let path = bin.join(name);
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
        let out = Command::new("sh")
            .arg("-c")
            .arg(script)
            .arg("sh")
            .args(args)
            .env("PATH", path)
            .env("CRUMPET_TEST_ROOT", &root)
            .env("ROOT", &root)
            .output()
            .unwrap();
        let calls = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        (out.status.code().unwrap_or(-1), format!("{calls}{}", String::from_utf8_lossy(&out.stdout)))
    }

    #[cfg(unix)]
    #[test]
    fn every_boot_layout_counts_as_whole_where_its_kernel_is() {
        let check = concat!(arch_root_sh!(), "all_whole");
        let grub =
            ["/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n", "/boot/vmlinuz-linux=x", "/boot/initramfs-linux.img=x"];
        assert_eq!(arch_root("grub", &grub, 9_000_000, "", check, &[]).0, 0);
        // CachyOS's installer: Limine, the hook's own folders, no presets, no /boot/vmlinuz-*.
        let mid = "4f1c0d2e9a7b4c3d8e6f5a4b3c2d1e0f";
        let cachy = [
            "/usr/lib/modules/7.3.9-1-cachyos/pkgbase=linux-cachyos\n".to_string(),
            "/usr/lib/modules/6.18.68-1-cachyos-lts/pkgbase=linux-cachyos-lts\n".to_string(),
            format!("/boot/{mid}/linux-cachyos/vmlinuz-linux-cachyos=x"),
            format!("/boot/{mid}/linux-cachyos/initramfs-linux-cachyos.img=x"),
            format!("/boot/{mid}/linux-cachyos-lts/vmlinuz-linux-cachyos-lts=x"),
            format!("/boot/{mid}/linux-cachyos-lts/initramfs-linux-cachyos-lts.img=x"),
            "/boot/limine.conf".to_string(),
        ];
        let files: Vec<&str> = cachy.iter().map(String::as_str).collect();
        assert_eq!(arch_root("limine", &files, 9_000_000, "", check, &[]).0, 0);
        // The lts kernel's files gone: named, and the code that says so.
        let (code, said) = arch_root("limine-lost", &files[..4], 9_000_000, "", check, &[]);
        assert_eq!(code, KERNEL_NOT_WHOLE);
        assert!(said.contains("Kernel files missing: linux-cachyos-lts 6.18.68-1-cachyos-lts"), "{said}");
        // systemd-boot through kernel-install, and a unified image.
        let bls = [
            "/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n",
            "/efi/a1b2c3/6.18.2-arch1-1/linux=x",
            "/efi/a1b2c3/6.18.2-arch1-1/initrd=x",
        ];
        assert_eq!(arch_root("bls", &bls, 9_000_000, "", check, &[]).0, 0);
        let uki = ["/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n", "/boot/EFI/Linux/arch-linux.efi=x"];
        assert_eq!(arch_root("uki", &uki, 9_000_000, "", check, &[]).0, 0);
        // A kernel image without its start-up image is not whole.
        assert_eq!(arch_root("half", &grub[..2], 9_000_000, "", check, &[]).0, KERNEL_NOT_WHOLE);

        // The same layouts read as the person, where /boot can be read.
        let host = |files: &[&str]| {
            files.iter().fold(demo_host(&platform("linux-x64-arch")), |h, f| {
                let (path, text) = f.split_once('=').unwrap_or((f, ""));
                h.file(path, text)
            })
        };
        assert!(arch_kernels_missing(&host(&files)).is_empty(), "Limine's own folders");
        assert_eq!(arch_kernels_missing(&host(&files[..4])), ["linux-cachyos-lts"]);
        assert!(arch_kernels_missing(&host(&bls)).is_empty() && arch_kernels_missing(&host(&uki)).is_empty());
        // /boot that the person cannot read (CachyOS's ESP, umask 0077): not "missing".
        let unreadable =
            demo_host(&platform("linux-x64-arch")).file("/usr/lib/modules/7.3.9-1-cachyos/pkgbase", "linux-cachyos\n");
        assert!(arch_kernels_missing(&unreadable).is_empty(), "cannot check here, so nothing is said");
        // ...but what a full disk during the kernel's step leaves outside /boot is seen
        // there too: modules unpacked and never indexed, or the package's record left
        // empty (retest 4 on CachyOS: emergency mode at the next start). A kernel with
        // its index, beside it, is not named, and is the way back.
        let cut = |extra: &[(&str, &str)]| {
            let host = demo_host(&platform("linux-x64-arch"))
                .file("/usr/lib/modules/7.3.9-1-cachyos/pkgbase", "linux-cachyos\n")
                .file("/usr/lib/modules/7.3.9-1-cachyos/kernel/fs/fat/vfat.ko.zst", "x")
                .file("/usr/lib/modules/6.18.67-1-cachyos-lts/pkgbase", "linux-cachyos-lts\n")
                .file("/usr/lib/modules/6.18.67-1-cachyos-lts/kernel/fs/fat/vfat.ko.zst", "x")
                .file("/usr/lib/modules/6.18.67-1-cachyos-lts/modules.dep", "kernel/fs/fat/vfat.ko.zst:\n")
                .file("/usr/lib/modules/6.18.67-1-cachyos-lts/modules.dep.bin", "x");
            extra.iter().fold(host, |h, (path, text)| h.file(path, text))
        };
        let index = "/usr/lib/modules/7.3.9-1-cachyos/modules.dep";
        let bin = "/usr/lib/modules/7.3.9-1-cachyos/modules.dep.bin";
        assert_eq!(arch_kernels_missing(&cut(&[])), ["linux-cachyos"], "modules never indexed");
        assert!(
            arch_kernels_missing(&cut(&[(index, "kernel/fs/fat/vfat.ko.zst:\n"), (bin, "x")])).is_empty(),
            "both whole as far as can be seen"
        );
        assert_eq!(
            arch_kernels_missing(&cut(&[(index, "kernel/fs/fat/vfat.ko.zst:\n")])),
            ["linux-cachyos"],
            "the index modprobe reads never written"
        );
        assert_eq!(
            arch_kernels_missing(&cut(&[(index, "x"), ("/var/lib/pacman/local/linux-cachyos-7.3.9-1/desc", "")])),
            ["linux-cachyos"],
            "its record left empty"
        );
        assert_eq!(arch_kernels_missing(&cut(&[(index, "")])), ["linux-cachyos"], "an index cut to nothing");
        // Started from the long-term kernel, the broken one is never the way back.
        let running = [("/proc/sys/kernel/osrelease", "6.18.67-1-cachyos-lts\n")];
        assert_eq!(way_back(&cut(&running)), None, "{:?}", way_back(&cut(&running)));
    }

    #[cfg(unix)]
    #[test]
    fn an_arch_update_puts_one_kernel_at_risk_at_a_time() {
        let grub = [
            "/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n",
            "/usr/lib/modules/6.12.60-1-lts/pkgbase=linux-lts\n",
            "/boot/vmlinuz-linux=x",
            "/boot/initramfs-linux.img=x",
            "/boot/vmlinuz-linux-lts=x",
            "/boot/initramfs-linux-lts.img=x",
        ];
        let groups = ["linux", "linux-headers", "nvidia", "--", "linux-lts", "--"];
        let (code, calls) = arch_root("split", &grub, 9_000_000, "", PACMAN_UPDATE, &groups);
        assert_eq!(code, 0, "{calls}");
        let calls: Vec<&str> = calls.lines().collect();
        assert_eq!(
            calls,
            [
                "-Syuw|--noconfirm|",
                "-Qu|",
                "-Qmq|",
                "-Sup|--noconfirm|--ignore|linux,linux-headers,nvidia,linux-lts|",
                "-Su|--noconfirm|--ignore|linux,linux-headers,nvidia,linux-lts|",
                "-S|--noconfirm|--needed|linux|linux-headers|nvidia|",
                "-S|--noconfirm|--needed|linux-lts|",
            ]
        );
        // linux cut short (its image gone after its own transaction): stopped there,
        // and linux-lts, not yet touched, is whole.
        let act = "case \"$*\" in *'--needed linux linux-headers'*) rm -f \"$ROOT/boot/initramfs-linux.img\";; esac";
        let (code, calls) = arch_root("cut", &grub, 9_000_000, act, PACMAN_UPDATE, &groups);
        assert_eq!(code, KERNEL_NOT_WHOLE, "{calls}");
        assert!(!calls.contains("|linux-lts|\n-S") && !calls.contains("--needed|linux-lts|"), "{calls}");
        // Where pacman cannot leave the kernels out, one transaction as before.
        let (code, calls) =
            arch_root("together", &grub, 9_000_000, "[ \"$1\" = -Sup ] && exit 1", PACMAN_UPDATE, &groups);
        assert_eq!(code, 0);
        assert!(calls.contains("-Su|--noconfirm|\n") && !calls.contains("--needed"), "{calls}");
    }

    #[cfg(unix)]
    #[test]
    fn arch_repair_checks_room_first_mends_empty_records_and_leaves_a_whole_kernel_alone() {
        let groups = ["linux", "--", "linux-lts", "--"];
        let base = [
            "/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n",
            "/usr/lib/modules/6.12.60-1-lts/pkgbase=linux-lts\n",
            "/boot/vmlinuz-linux-lts=x",
            "/boot/initramfs-linux-lts.img=x",
            "/boot/vmlinuz-linux=x",
            "/var/lib/pacman/local/foo-1.0-1/desc",
            "/var/lib/pacman/local/foo-1.0-1/files=%FILES%\n",
            "/var/lib/pacman/local/bar-2.0-1/desc=%NAME%\nbar\n",
            "/var/lib/pacman/local/bar-2.0-1/files=%FILES%\n",
            "/var/cache/pacman/pkg/foo-1.0-1-x86_64.pkg.tar.zst",
            "/var/cache/pacman/pkg/foo-1.0-1-x86_64.pkg.tar.zst.sig",
        ];
        // A nearly full disk: nothing at all, and said as that.
        let (code, calls) = arch_root("full", &base, 300_000, "", PACMAN_REPAIR, &groups);
        assert_eq!((code, calls.as_str()), (ROOM_DROPPED, ""));
        let (code, calls) = arch_root("mend", &base, 9_000_000, "", PACMAN_REPAIR, &groups);
        // (The made-up regenerator does not write linux's start-up image: still not whole.)
        assert_eq!(code, KERNEL_NOT_WHOLE, "{calls}");
        // The emptied record: written anew from the archive of its own version, and that
        // archive installed again, with nothing allowed to be written over.
        let archive = calls.lines().filter(|call| call.ends_with("/foo-1.0-1-x86_64.pkg.tar.zst|"));
        let how: Vec<&str> = archive.filter_map(|call| call.split("|/").next()).collect();
        assert_eq!(how, ["-Udd|--dbonly|--noconfirm", "-Udd|--noconfirm"], "{calls}");
        assert!(!calls.contains("--overwrite"), "{calls}");
        // linux, not whole, installed again by itself; linux-lts, whole, left alone.
        assert!(calls.contains("-S|--noconfirm|linux|\n") && !calls.contains("-S|--noconfirm|linux-lts|"), "{calls}");
        assert!(calls.contains("limine-mkinitcpio"), "the layout's own tool, not mkinitcpio -P: {calls}");
        // All well, and a pacman that failed is not reported as success.
        let mut whole = base.to_vec();
        whole.push("/boot/initramfs-linux.img=x");
        assert_eq!(arch_root("well", &whole, 9_000_000, "", PACMAN_REPAIR, &groups).0, 0);
        let (code, _) = arch_root("failing", &whole, 9_000_000, "[ \"$1\" = -Udd ] && exit 1", PACMAN_REPAIR, &groups);
        assert_eq!(code, 1, "its own failures in its code");
    }

    /// While another program is changing the packages, nothing of pacman's looks broken:
    /// no Repair, no restart, only that an update is under way. The same program sitting
    /// idle, with no lock or beside one left behind before it began, blocks nothing.
    #[test]
    fn no_arch_repair_is_offered_while_another_program_updates_the_system() {
        let report = describe(&whole_log(""), &platform("linux-x64-arch"));
        let begun = "[2026-12-19T10:00:00+0000] [ALPM] transaction started\n";
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        for name in ["pacman", "packagekitd", "pamac-daemon", "pamac"] {
            let runs = |host: FakeHost| {
                host.command(&format!("pgrep -x {name}"), 0, "77\n").command(
                    &format!("ps -C {name} -o etimes="),
                    0,
                    "    100\n",
                )
            };
            let locked = |ago: u64| {
                let mut host = runs(whole_log(begun)).file(PACMAN_LOCK, "").file("/run/reboot-required", "");
                host.modified.insert(PACMAN_LOCK.to_string(), now - ago);
                host
            };
            let found = check(&locked(20), &report);
            assert_eq!((found.repair, found.installing, found.restart_needed), (None, true, false), "{name}");
            // A kernel's start-up image is away while its transaction runs.
            let away = locked(20).file("/boot/initramfs-linux.img", "");
            assert_eq!(arch_kernels_missing(&away), ["linux"]);
            assert_eq!(check(&away, &report).repair, None, "{name}");
            // Asked for all the same (the page is from before): no password is asked for.
            let refused = repair(&away, Repair::ArchKernels, &mut |_| {}).unwrap_err().to_string();
            assert!(refused.contains("another updater is running"), "{refused}");
            assert!(away.streamed.lock().unwrap().is_empty());
            let waits = preflight(&locked(20), &report, &[], true).unwrap_err().to_string();
            assert!(waits.contains(&format!("({name})")), "{waits}");
            // Idle, with no lock: nothing is under way, and what was cut off is mended.
            let idle = check(&runs(whole_log(begun)), &report);
            assert!(!idle.installing);
            if name != "pacman" {
                assert_eq!(idle.repair, Some(Repair::PacmanUnfinished), "{name}");
            }
            assert_eq!(check(&runs(whole_log("")), &report).repair, None);
            // Begun after the lock was made: not its own, but one a cut left behind.
            let left = check(&locked(1000), &report);
            assert_eq!((left.repair, left.installing), (Some(Repair::PacmanLock), false), "{name}");
        }
        // The root script's own answer, where the person's check could not tell.
        let mut host = whole_log(begun);
        host.install_code = OTHER_AT_WORK;
        let refused = repair(&host, Repair::PacmanUnfinished, &mut |_| {}).unwrap_err().to_string();
        assert!(refused.contains("another updater is running"), "{refused}");
        let refused = update(&host, &report, &mut |_| {}).unwrap_err().to_string();
        assert!(refused.contains("another updater is running"), "{refused}");
    }

    /// The root scripts look who has pacman's lock open, whatever the program is called
    /// (here the shell itself, before the script begins), and leave everything alone.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_arch_scripts_leave_a_lock_that_somebody_holds_alone() {
        let files = [
            "/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n",
            "/boot/vmlinuz-linux=x",
            "/boot/initramfs-linux.img=x",
            "/etc/mkinitcpio.d/linux.preset",
            "/var/lib/pacman/local/foo-1.0-1/desc",
            "/var/cache/pacman/pkg/foo-1.0-1-x86_64.pkg.tar.zst",
            "/var/lib/pacman/db.lck",
        ];
        let after = "trap 'for f in var/lib/pacman/db.lck etc/mkinitcpio.d/linux.preset var/lib/pacman/local/foo-1.0-1/desc; do [ -e \"$ROOT/$f\" ] && echo \"kept $f\"; done' EXIT; ";
        let held = "exec 9<\"$ROOT/var/lib/pacman/db.lck\"; ";
        let groups = ["linux", "--"];
        for (tag, script) in [("held-repair", PACMAN_REPAIR), ("held-update", PACMAN_UPDATE)] {
            let (code, said) = arch_root(tag, &files, 9_000_000, "", &format!("{after}{held}{script}"), &groups);
            assert_eq!(code, OTHER_AT_WORK, "{said}");
            assert_eq!(said.matches("kept ").count(), 3, "{said}");
            assert!(!said.contains('|'), "pacman is not run: {said}");
        }
        // Nobody has it open: left behind by a cut, taken away, and the repair done.
        let (_, said) = arch_root("left", &files, 9_000_000, "", &format!("{after}{PACMAN_REPAIR}"), &groups);
        assert!(!said.contains("kept var/lib/pacman/db.lck") && said.contains("-Udd|--dbonly|--noconfirm|"), "{said}");
    }

    /// `IgnorePkg` and `IgnoreGroup`: a held kernel or driver is never named to
    /// `pacman -S`, which would install it all the same; its kernel's group waits
    /// whole, the log says so, and the other kernel is still updated.
    #[cfg(unix)]
    #[test]
    fn what_the_person_holds_back_stays_out_of_the_kernels_turn() {
        let files = [
            "/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n",
            "/usr/lib/modules/6.12.60-1-lts/pkgbase=linux-lts\n",
            "/boot/vmlinuz-linux=x",
            "/boot/initramfs-linux.img=x",
            "/boot/vmlinuz-linux-lts=x",
            "/boot/initramfs-linux-lts.img=x",
            "/var/cache/pacman/pkg/linux-6.18.2-1-x86_64.pkg.tar.zst",
        ];
        let groups = ["linux", "linux-headers", "nvidia", "--", "linux-lts", "--"];
        for held in ["linux", "nvidia"] {
            let act = format!(
                "[ \"$1\" = -Qu ] && printf '%s\\n' 'linux-lts 1-1 -> 2-1' '{held} 6.18.2-1 -> 6.18.3-1 [ignored]'"
            );
            for (tag, script) in [("update", PACMAN_UPDATE), ("repair", PACMAN_REPAIR)] {
                let (code, said) = arch_root(&format!("{tag}-{held}"), &files, 9_000_000, &act, script, &groups);
                assert_eq!(code, 0, "{said}");
                assert!(said.contains("-S|--noconfirm|--needed|linux-lts|\n"), "{said}");
                assert!(!said.contains("--needed|linux|"), "{said}");
                assert!(said.contains(&format!("Held back in pacman's settings: {held}. Left alone")), "{said}");
            }
            // Where it all has to be one transaction, they are left out of that too.
            let act = format!("{act}\n[ \"$1\" = -Sup ] && exit 1");
            let (_, said) = arch_root(&format!("one-{held}"), &files, 9_000_000, &act, PACMAN_UPDATE, &groups);
            assert!(said.contains("-Su|--noconfirm|--ignore|linux,linux-headers,nvidia|\n"), "{said}");
        }
        // A held kernel that lost its start-up image: put back at its own version, from
        // pacman's cache, and never at the newer one.
        let mut lost = files.to_vec();
        lost.remove(3);
        let act = "case \"$1 $2\" in '-Qu ') echo 'linux 6.18.2-1 -> 6.18.3-1 [ignored]';; '-Q linux') echo 'linux 6.18.2-1';; esac";
        let (_, said) = arch_root("held-lost", &lost, 9_000_000, act, PACMAN_REPAIR, &groups);
        assert!(said.contains("/linux-6.18.2-1-x86_64.pkg.tar.zst|\n") && said.contains("-Udd|--noconfirm|"), "{said}");
        assert!(!said.contains("-S|--noconfirm|linux|"), "{said}");
    }

    /// The page says what is held back instead of counting it as waiting, and an app
    /// can be installed although it waits for good.
    #[test]
    fn what_pacman_holds_back_is_said_as_held() {
        let host = |listed: &str| {
            whole_log("")
                .file("/var/lib/pacman/local/linux-6.18.2-1/desc", "%NAME%\nlinux\n\n%BASE%\nlinux\n")
                .file("/var/lib/pacman/local/nvidia-580.1-1/desc", "%NAME%\nnvidia\n\n%DEPENDS%\nlinux\n")
                .command("checkupdates", 0, "nvidia 580.1-1 -> 581.1-1\nzlib 1.3-1 -> 1.3.1-1\n")
                .command("pacman -Qu", 0, listed)
        };
        let held = "linux 6.18.2-1 -> 6.18.3-1 [ignored]\nnvidia 580.1-1 -> 581.1-1\n";
        let both = host(&format!("{held}zlib 1.3-1 -> 1.3.1-1\n"));
        let found = check(&both, &describe(&both, &platform("linux-x64-arch")));
        assert_eq!(found.held, ["linux", "nvidia"]);
        let names: Vec<&str> =
            found.pending.iter().filter(|p| p.manager == Manager::Pacman).map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["zlib"]);
        assert!(lists_ahead(&both) && !lists_ahead(&host(held)));
    }

    /// Where a system keeps its kernel is read from its preset (Manjaro names the files
    /// after the series, not the package), a unified image counts wherever the EFI disk
    /// is, and an old kernel's folder that `kernel-modules-hook` put back until the
    /// restart is not asked for its files: none of these is "may not start".
    #[cfg(unix)]
    #[test]
    fn a_kernel_kept_its_own_way_is_whole_and_a_missing_one_still_is_not() {
        let check = concat!(arch_root_sh!(), "all_whole");
        let whole = |tag: &str, files: &[&str]| {
            let host = files.iter().fold(demo_host(&platform("linux-x64-arch")), |h, f| {
                let (path, text) = f.split_once('=').unwrap_or((f, ""));
                h.file(path, text)
            });
            let host = host.file("/boot/loader", "");
            (arch_root(tag, files, 9_000_000, "", check, &[]).0 == 0, arch_kernels_missing(&host).is_empty())
        };
        let manjaro = [
            "/usr/lib/modules/6.12.60-1-MANJARO/pkgbase=linux612\n",
            "/etc/mkinitcpio.d/linux612.preset=ALL_kver=\"/boot/vmlinuz-6.12-x86_64\"\ndefault_image=\"/boot/initramfs-6.12-x86_64.img\"\n",
            "/boot/vmlinuz-6.12-x86_64=x",
            "/boot/initramfs-6.12-x86_64.img=x",
        ];
        assert_eq!(whole("manjaro", &manjaro), (true, true));
        assert_eq!(whole("manjaro-lost", &manjaro[..3]), (false, false));
        for esp in ["/boot", "/efi", "/boot/efi"] {
            let image = format!("{esp}/EFI/Linux/arch-linux.efi=x");
            let uki = ["/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n", "/boot/vmlinuz-linux=x", &image];
            assert_eq!(whole("uki-esp", &uki), (true, true), "{esp}");
        }
        // The long-term kernel's image is not the other's.
        let other = [
            "/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n",
            "/usr/lib/modules/6.12.60-1-lts/pkgbase=linux-lts\n",
            "/efi/EFI/Linux/arch-linux-lts.efi=x",
        ];
        assert_eq!(whole("uki-other", &other), (false, false));
        // An old folder put back beside the one the package's record names.
        let hook = [
            "/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n",
            "/usr/lib/modules/6.18.3-arch1-1/pkgbase=linux\n",
            "/var/lib/pacman/local/linux-6.18.3.arch1-1/desc=%NAME%\nlinux\n",
            "/var/lib/pacman/local/linux-6.18.3.arch1-1/files=%FILES%\nusr/\nusr/lib/modules/6.18.3-arch1-1/pkgbase\n",
            "/efi/a1b2/6.18.3-arch1-1/linux=x",
            "/efi/a1b2/6.18.3-arch1-1/initrd=x",
        ];
        assert_eq!(whole("hook", &hook), (true, true));
        assert_eq!(whole("hook-lost", &hook[..5]), (false, false));
    }

    /// An EFI disk that only root can read (EndeavourOS mounts `/efi` so) may have the
    /// kernel: "cannot check here", and not "Your computer may not start". Where the
    /// kernel's place is in `/boot`, what is missing there is still said.
    #[test]
    fn a_kernel_that_may_be_on_a_closed_efi_disk_is_not_called_missing() {
        let base = |esp: &str| {
            demo_host(&platform("linux-x64-arch"))
                .file("/usr/lib/modules/6.18.2-arch1-1/pkgbase", "linux\n")
                .file("/boot/amd-ucode.img", "x")
                .file(
                    "/proc/mounts",
                    &format!("/dev/sda2 / ext4 rw 0 0\n/dev/sda1 {esp} vfat rw,fmask=0137,dmask=0027 0 0\n"),
                )
        };
        for esp in ["/efi", "/boot/efi"] {
            assert!(arch_kernels_missing(&base(esp)).is_empty(), "{esp}");
            // GRUB, with the EFI disk for its loader alone.
            let grub = base(esp).file("/boot/vmlinuz-linux", "x").file("/boot/grub/grub.cfg", "x");
            assert_eq!(arch_kernels_missing(&grub), ["linux"], "{esp}");
            assert_eq!(arch_kernels_missing(&base(esp).file("/boot/initramfs-linux.img", "x")), ["linux"], "{esp}");
            // A unified image there by its preset, with the bare kernel in /boot.
            let preset = format!("ALL_kver=\"/boot/vmlinuz-linux\"\ndefault_uki=\"{esp}/EFI/Linux/arch-linux.efi\"\n");
            let uki = base(esp).file("/boot/vmlinuz-linux", "x").file("/etc/mkinitcpio.d/linux.preset", &preset);
            assert!(arch_kernels_missing(&uki).is_empty(), "{esp}");
        }
        // Not mounted, or open and without it: missing.
        assert_eq!(arch_kernels_missing(&base("/data")), ["linux"]);
        assert_eq!(arch_kernels_missing(&base("/efi").file("/efi/EFI/BOOT/BOOTX64.EFI", "x")), ["linux"]);
    }

    /// Repair where the update cannot go in: nothing is installed at a newer version
    /// ahead of the rest, but a kernel that is missing and to be had no other way.
    #[cfg(unix)]
    #[test]
    fn arch_repair_brings_nothing_in_ahead_of_an_update_that_failed() {
        let files = [
            "/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n",
            "/boot/vmlinuz-linux=x",
            "/boot/initramfs-linux.img=x",
            "/var/cache/pacman/pkg/kmod-34-1-x86_64.pkg.tar.zst",
        ];
        let act = "case \"$*\" in '-Syuw --noconfirm') exit 1;; -Qkq) echo 'systemd /usr/lib/systemd/systemd'; echo 'kmod /usr/bin/kmod';; \
            '-Q systemd') echo 'systemd 257-1';; '-Q kmod') echo 'kmod 34-1';; *'%v systemd') echo 258-1;; esac";
        let (code, said) = arch_root("behind", &files, 9_000_000, act, PACMAN_REPAIR, &["linux", "--"]);
        assert_eq!(code, 1, "{said}");
        assert!(!said.lines().any(|call| call.starts_with("-S|")), "{said}");
        assert!(said.contains("-Udd|--noconfirm|") && said.contains("/kmod-34-1-x86_64.pkg.tar.zst|"), "{said}");
        assert!(said.contains("Not put back: systemd 257-1\n") && !said.contains("Not put back: kmod"), "{said}");
        // Whole start-up images are not built again from what is still damaged.
        assert!(!said.contains("limine-mkinitcpio\n"), "{said}");
        let (_, said) = arch_root("behind-kernel", &files[..2], 9_000_000, act, PACMAN_REPAIR, &["linux", "--"]);
        assert!(said.contains("-S|--noconfirm|linux|\n") && said.contains("limine-mkinitcpio\n"), "{said}");
    }

    /// A kernel or a module from the AUR, or built by hand, is never asked of pacman's
    /// repositories, which would refuse everything named with it.
    #[cfg(unix)]
    #[test]
    fn what_pacman_s_repositories_do_not_have_holds_nothing_else_up() {
        let files = [
            "/usr/lib/modules/6.18.2-tkg/pkgbase=linux-git\n",
            "/usr/lib/modules/6.12.60-1-lts/pkgbase=linux-lts\n",
            "/boot/vmlinuz-linux-git=x",
            "/boot/initramfs-linux-git.img=x",
            "/boot/vmlinuz-linux-lts=x",
            "/boot/initramfs-linux-lts.img=x",
        ];
        let act =
            "case \"$*\" in -Qmq) printf 'linux-git\\naurmod\\naurapp\\n';; '-S '*linux-git*|'-S '*aur*) exit 1;; \
            -Qkq) printf 'aurapp /usr/bin/aurapp\\nfoo /usr/bin/foo\\n';; '-Q aurapp') echo 'aurapp 1-1';; esac";
        let groups = ["linux-git", "--", "linux-lts", "aurmod", "--"];
        let (code, said) = arch_root("foreign", &files, 9_000_000, act, PACMAN_UPDATE, &groups);
        assert_eq!(code, 0, "{said}");
        assert!(said.contains("-S|--noconfirm|--needed|linux-lts|\n"), "{said}");
        let (code, said) = arch_root("foreign-repair", &files, 9_000_000, act, PACMAN_REPAIR, &groups);
        assert_eq!(code, NOT_ALL_PUT_BACK, "{said}");
        assert!(said.contains("-S|--noconfirm|foo|\n") && said.contains("Not put back: aurapp 1-1\n"), "{said}");
    }

    /// Files that are there but damaged are found by their sizes and checksums, and a
    /// record is never lost: moved aside and not mended, it goes back.
    #[cfg(unix)]
    #[test]
    fn arch_repair_finds_damaged_files_and_never_loses_a_record() {
        let files = [
            "/usr/lib/modules/6.18.2-arch1-1/pkgbase=linux\n",
            "/boot/vmlinuz-linux=x",
            "/boot/initramfs-linux.img=x",
            "/var/log/pacman.log=[2026-12-19T10:00:00+0000] [ALPM] transaction started\n",
        ];
        let act = "[ \"$1\" = -Qkk ] && { echo \"warning: glibc: $ROOT/usr/lib/libc.so.6 (Size mismatch)\"; \
            echo \"warning: zlib: $ROOT/usr/lib/libz.so.1 (SHA256 checksum mismatch)\"; echo \"warning: mine: $ROOT/etc/mine.conf (Size mismatch)\"; \
            echo \"warning: old: $ROOT/usr/bin/old (Modification time mismatch)\"; } >&2";
        let script = format!("trap 'cat \"$ROOT/var/log/pacman.log\"; ls \"$ROOT/var/lib/pacman/local\" | sed s/^/has./' EXIT; {PACMAN_REPAIR}");
        let (code, said) = arch_root("damaged", &files, 9_000_000, act, &script, &["linux", "--"]);
        assert_eq!(code, 0, "{said}");
        assert!(said.contains("-S|--noconfirm|glibc|zlib|\n"), "{said}");
        // Done, and pacman's log no longer says that something was left unfinished.
        assert!(said.contains("[CRUMPET] repair completed"), "{said}");
        assert!(!pacman_unfinished(&whole_log(&said)) && pacman_unfinished(&whole_log(&files[3][20..])));

        // An archive that cannot be installed; a record an earlier Repair left aside; and
        // one left aside of a package that was removed since.
        let mut kept = files[..3].to_vec();
        kept.extend([
            "/var/log/pacman.log=[t] [ALPM] upgraded bar (1-1 -> 2.0-1)\n[t] [ALPM] removed gone (1-1)\n",
            "/var/lib/pacman/local/foo-1.0-1/desc",
            "/var/cache/pacman/pkg/foo-1.0-1-x86_64.pkg.tar.zst",
            "/var/lib/pacman/crumpet-aside/bar-2.0-1/desc",
            "/var/lib/pacman/crumpet-aside/gone-1-1/desc",
        ]);
        let (code, said) =
            arch_root("aside", &kept, 9_000_000, "[ \"$1\" = -Udd ] && exit 1", &script, &["linux", "--"]);
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("has.bar-2.0-1\nhas.foo-1.0-1\n") && !said.contains("has.gone"), "{said}");

        // The check offers Repair for such a record.
        let report = describe(&whole_log(""), &platform("linux-x64-arch"));
        let aside = |log: &str| whole_log(log).file("/var/lib/pacman/crumpet-aside/bar-2.0-1/desc", "");
        assert_eq!(check(&aside(""), &report).repair, Some(Repair::PacmanUnfinished));
        assert_eq!(check(&aside("[t] [ALPM] removed bar (2.0-1)\n"), &report).repair, None);
        let known = aside("").file("/var/lib/pacman/local/bar-2.1-1/desc", "%NAME%\nbar\n");
        assert_eq!(check(&known, &report).repair, None);
        // And after a transaction that pacman itself wrote down as failed.
        let failed = "[t] [ALPM] transaction started\n[t] [ALPM] error: problem occurred while upgrading systemd\n[t] [ALPM] transaction failed\n";
        assert_eq!(check(&whole_log(failed), &report).repair, Some(Repair::PacmanUnfinished));
        let after = format!("{failed}[t] [ALPM] transaction started\n[t] [ALPM] transaction completed\n");
        assert_eq!(check(&whole_log(&after), &report).repair, None);
    }

    /// Why Repair stopped, or what it could not put back, in words and not as a code.
    #[test]
    fn arch_repair_says_what_it_could_not_do() {
        let mut host = whole_log("");
        host.tool_lines.clear();
        host.install_code = NOT_ALL_PUT_BACK;
        host.install_lines = vec!["Not put back: aurapp 1-1".into(), "Not put back: systemd 257-1".into()];
        let told = repair(&host, Repair::PacmanUnfinished, &mut |_| {}).unwrap_err().told("");
        assert_eq!(told.summary, "Repaired, except for some packages.");
        assert!(told.detail.contains(": aurapp 1-1, systemd 257-1."), "{}", told.detail);
        host.install_code = 1;
        host.install_lines = vec![
            ":: Do you want to skip the above package for this upgrade? [y/N] error: failed to prepare transaction (could not satisfy dependencies)".into(),
            ":: unable to satisfy dependency 'gone-lib' required by app".into(),
            "Not put back: systemd 257-1".into(),
        ];
        let told = repair(&host, Repair::PacmanUnfinished, &mut |_| {}).unwrap_err().told("");
        assert_eq!(told.summary, "The repair could not finish.");
        assert!(told.detail.contains("dependency 'gone-lib' required by app"), "{}", told.detail);
        assert_eq!(told.action, crumpet_fetch::told::Action::Repair);
    }

    /// A new Ubuntu has never fetched its lists, and Flatpak was not to be had there.
    #[test]
    fn an_install_fetches_the_lists_it_goes_by_where_there_are_none_or_old_ones() {
        let install = ["apt-get", "install", "-y", "flatpak"];
        let now = 1_800_000_000;
        let lists = "/var/lib/apt/lists";
        let mut host = FakeHost::default().file(lists, "");
        host.modified.insert(lists.to_string(), now - 60);
        let text = fresh_lists_first(&host, &install, now).expect("there are none, however new the folder");
        assert!(text.contains("apt-get update 2>&1; "), "{text}");
        let mut host = host.file(&format!("{lists}/archive.ubuntu.com_main_binary-amd64_Packages"), "Package: x");
        assert_eq!(fresh_lists_first(&host, &install, now), None, "fetched a minute ago");
        host.modified.insert(lists.to_string(), now - 90_000);
        assert!(fresh_lists_first(&host, &install, now).is_some(), "more than a day old");
        host.modified.insert("/var/lib/apt/periodic/update-success-stamp".to_string(), now - 60);
        assert_eq!(fresh_lists_first(&host, &install, now), None, "looked at a minute ago, with nothing newer");
        assert_eq!(fresh_lists_first(&host, &["apt-get", "remove", "-y", "flatpak"], now), None);
        assert_eq!(fresh_lists_first(&host, &["pacman", "-S", "flatpak"], now), None);
        // postmarketOS's, whose folder is there from the start.
        let (apk, lists) = (["apk", "add", "flatpak"], "/var/cache/apk");
        let mut host = FakeHost::default().file(lists, "");
        host.modified.insert(lists.to_string(), now - 60);
        assert!(fresh_lists_first(&host, &apk, now).unwrap().contains("apk update"), "there are none");
        let mut host = host.file(&format!("{lists}/APKINDEX.b7dd6be9.tar.gz"), "x");
        assert_eq!(fresh_lists_first(&host, &apk, now), None, "fetched a minute ago");
        host.modified.insert(lists.to_string(), now - 90_000);
        assert!(fresh_lists_first(&host, &apk, now).is_some(), "more than a day old");
    }

    /// A new Ubuntu fetches its lists by itself in its first minutes, and apt gives up at once
    /// where another holds them. Waited for that alone: not for a source that is broken.
    #[test]
    #[cfg(target_os = "linux")]
    fn the_lists_are_waited_for_while_another_fetches_them() {
        let dir = std::env::temp_dir().join(format!("bilby-lists-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let here = |name: &str| dir.join(name).display().to_string();
        // It fails, and as it fails the third time the other one lets go; then it ends well.
        let apt = "#!/bin/sh\ncd \"$(dirname \"$0\")\"\n[ -e free ] && exit 0\necho x >> tried\n\
            [ $(wc -l < tried) -lt 3 ] || touch free\nexit 100\n";
        crate::test_program::a_program(&dir.join("apt-get"), apt);
        std::fs::write(dir.join("lock"), "").unwrap();
        let inode = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(dir.join("lock")).unwrap());
        let text = fresh_lists_first(&FakeHost::default(), &["apt-get", "install", "-y", "flatpak"], 0).unwrap();
        let text = text
            .replace("/var/lib/apt/lists/lock", &here("lock"))
            .replace("/proc/locks", &here("locks"))
            .replace("sleep 3", ":")
            .replace("apt-get", &here("apt-get"));
        let tries = |locks: String| {
            let _ = std::fs::remove_file(dir.join("tried"));
            let _ = std::fs::remove_file(dir.join("free"));
            std::fs::write(dir.join("locks"), locks).unwrap();
            let run = std::process::Command::new("sh").args(["-c", &format!("{text}echo on")]).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&run.stdout), "on\n", "it goes on whatever came of it");
            std::fs::read_to_string(dir.join("tried")).unwrap().lines().count()
        };
        assert_eq!(tries(format!("1: POSIX  ADVISORY  WRITE 812 fd:01:{inode} 0 EOF\n")), 3);
        assert_eq!(tries(format!("1: POSIX  ADVISORY  WRITE 812 fd:01:{inode}7 0 EOF\n")), 1, "another file's");
        std::fs::remove_file(dir.join("lock")).unwrap();
        assert_eq!(tries("1: POSIX  ADVISORY  WRITE 812 fd:01:9 0 EOF\n".to_string()), 1, "there is no lock");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// apt ends well when it reached no server; and openSUSE's and Alpine's lists have an
    /// age and are fetched again when asked for.
    #[test]
    fn a_refresh_that_fetched_nothing_is_not_a_success_and_every_list_has_an_age() {
        let mut debian = demo_host(&platform("linux-x64-debian"));
        let report = describe(&debian, &platform("linux-x64-debian"));
        debian.tool_lines.clear();
        debian.install_lines = vec!["Reading package lists...".into()];
        assert!(refresh_lists(&debian, &report, &mut |_| {}).is_ok());
        debian.install_lines = vec![
            "W: Failed to fetch http://deb.debian.org/debian/dists/trixie/InRelease  Could not connect".into(),
            "W: Some index files failed to download. They have been ignored, or old ones used instead.".into(),
        ];
        let told = refresh_lists(&debian, &report, &mut |_| {}).unwrap_err().told("");
        assert_eq!(told.summary, "The list of updates could not be fetched.");

        let suse = || demo_host(&platform("linux-x64-fedora"));
        let mut report = describe(&suse(), &platform("linux-x64-fedora"));
        report.managers = vec![Manager::Zypper];
        let asked = suse();
        refresh_lists(&asked, &report, &mut |_| {}).unwrap();
        assert_eq!(*asked.streamed.lock().unwrap(), ["pkexec zypper --non-interactive refresh"]);
        let index = "/var/cache/zypp/raw/repo-oss/repodata/repomd.xml";
        let mut fetched = suse().file(index, "x").file("/var/cache/zypp/raw", "");
        fetched.modified.insert(index.to_string(), 1_700_000_000);
        assert_eq!(check(&fetched, &report).lists_fetched, Some(1_700_000_000));
        assert_eq!(check(&suse(), &report).lists_fetched, None, "nowhere to look");
        let none = check(&suse().file("/var/cache/zypp/raw", ""), &report);
        assert_eq!(none.lists_fetched, Some(0));
        assert!(none.problems.iter().any(|problem| problem == APT_NO_LISTS), "{:?}", none.problems);

        report.managers = vec![Manager::Apk];
        let mut alpine = suse().file("/var/cache/apk/APKINDEX.b7dd6be9.tar.gz", "x");
        alpine.modified.insert("/var/cache/apk/APKINDEX.b7dd6be9.tar.gz".to_string(), 1_600_000_000);
        alpine.modified.insert("/var/cache/apk".to_string(), 1_700_000_000);
        assert_eq!(check(&alpine, &report).lists_fetched, Some(1_700_000_000));
    }

    /// One bad answer from the system's own archive never leads to it being switched off.
    #[test]
    fn the_system_s_own_archive_is_not_offered_to_be_switched_off() {
        let sources = "/etc/apt/sources.list.d/ubuntu.sources";
        let ubuntu = "Types: deb\nURIs: http://archive.ubuntu.com/ubuntu\nSuites: noble noble-updates noble-backports\nComponents: main\n";
        let added = "deb http://ppa.example.org/tools/ubuntu noble main\n";
        let mut host = demo_host(&platform("linux-x64-debian"))
            .file("/etc/os-release", "ID=ubuntu\nVERSION_CODENAME=noble\nUBUNTU_CODENAME=noble\n")
            .file(sources, ubuntu)
            .file("/etc/apt/sources.list.d/tools.list", added);
        let report = describe(&host, &platform("linux-x64-debian"));
        host.install_code = 100;
        let own = "E: The repository 'http://archive.ubuntu.com/ubuntu noble-backports Release' does not have a Release file.";
        host.install_lines = vec![own.into()];
        let told = refresh_lists(&host, &report, &mut |_| {}).unwrap_err().told("");
        assert_eq!(told.summary, "The system's own software source could not be read.");
        assert_eq!(told.action, crumpet_fetch::told::Action::TryAgain);
        // Asked for all the same (a page from before): refused, and no password asked for.
        let before = host.streamed.lock().unwrap().len();
        assert!(
            switch_off_source(&host, &format!("{sources} http://archive.ubuntu.com/ubuntu noble-backports")).is_err()
        );
        assert_eq!(host.streamed.lock().unwrap().len(), before);
        // One that was added, failing beside it: that one alone is offered.
        let theirs =
            "E: The repository 'http://ppa.example.org/tools/ubuntu noble Release' does not have a Release file.";
        host.install_lines = vec![own.into(), theirs.into()];
        let told = refresh_lists(&host, &report, &mut |_| {}).unwrap_err().told("");
        let off = "/etc/apt/sources.list.d/tools.list http://ppa.example.org/tools/ubuntu noble".to_string();
        assert_eq!(told.action, crumpet_fetch::told::Action::SwitchOffSource(off));
        assert!(!told.detail.contains("archive.ubuntu.com"), "{}", told.detail);
    }

    /// The third retest on Arch and CachyOS, by its logs: what a full disk or a cut
    /// during a kernel's own step left, and what was taken for it.
    #[cfg(unix)]
    #[test]
    fn arch_repair_finds_what_a_full_disk_or_a_cut_left_of_a_kernel() {
        let groups = ["linux", "--"];
        let mtree = "#mtree\n/set type=file\n./.BUILDINFO time=1\n./.PKGINFO time=1\n";
        let base = [
            "/usr/lib/modules/7.3.9-arch1-1/pkgbase=linux\n",
            "/boot/vmlinuz-linux=x",
            // A package with no files of its own: an empty `files` is how it always is.
            "/var/lib/pacman/local/base-3-2/desc=%NAME%\nbase\n".to_string().leak(),
            "/var/lib/pacman/local/base-3-2/files",
            format!("/var/lib/pacman/local/base-3-2/mtree={mtree}").leak(),
        ];
        // A0x: a healthy Arch with metapackages is not "an earlier update did not finish".
        let mut healthy = base.to_vec();
        healthy.push("/boot/initramfs-linux.img=x");
        let (code, calls) = arch_root("meta", &healthy, 9_000_000, "", PACMAN_REPAIR, &groups);
        assert_eq!(code, 0, "{calls}");
        assert!(!calls.contains("Mending") && !calls.contains("|-U|"), "base is not mended: {calls}");
        // A15: the disk filled while linux's image was written: a 0-byte initramfs and an
        // empty preset. Not whole; Repair takes the empty preset away, for linux's
        // install to write it again, and GRUB's menu is not written with no image.
        let mut full = base.to_vec();
        full.extend(["/boot/initramfs-linux.img", "/etc/mkinitcpio.d/linux.preset", "/boot/grub/grub.cfg=menu"]);
        let check = concat!(arch_root_sh!(), "all_whole");
        assert_eq!(arch_root("zero", &full, 9_000_000, "", check, &[]).0, KERNEL_NOT_WHOLE);
        let (code, calls) = arch_root("zero-repair", &full, 9_000_000, "", PACMAN_REPAIR, &groups);
        assert_eq!(code, KERNEL_NOT_WHOLE, "{calls}");
        assert!(calls.contains("Taking away the empty") && calls.contains("linux.preset"), "{calls}");
        assert!(calls.contains("-S|--noconfirm|linux|\n"), "linux installed again: {calls}");
        assert!(calls.contains("GRUB's menu is left as it was") && !calls.contains("grub-mkconfig"), "{calls}");
        // A10/C11: a cut during linux's own step: its modules and pkgbase gone, its
        // record only an mtree. Still a kernel, and not whole; Repair moves the record
        // aside before installing it again (pacman refuses an unreadable one).
        let cut = [
            "/usr/lib/modules/6.12.60-1-lts/pkgbase=linux-lts\n",
            "/boot/vmlinuz-linux-lts=x",
            "/boot/initramfs-linux-lts.img=x",
            format!("/var/lib/pacman/local/linux-7.3.9.arch1-1/mtree={mtree}./usr/lib/modules/x time=1\n").leak(),
            "/var/cache/pacman/pkg/linux-7.3.9.arch1-1-x86_64.pkg.tar.zst",
        ];
        let (code, said) = arch_root("lost", &cut, 9_000_000, "", check, &[]);
        assert_eq!(code, KERNEL_NOT_WHOLE, "{said}");
        assert!(said.contains("Kernel files missing: linux -"), "{said}");
        let groups = ["linux", "--", "linux-lts", "--"];
        let (_, calls) = arch_root("lost-repair", &cut, 9_000_000, "", PACMAN_REPAIR, &groups);
        assert!(calls.contains("Mending the empty record of linux-7.3.9.arch1-1"), "{calls}");
        assert!(calls.contains("-Udd|--dbonly|--noconfirm|"), "{calls}");
        assert!(!calls.contains("-S|--noconfirm|linux-lts|"), "the working kernel is left alone: {calls}");
        // A full disk that stopped depmod with `/boot` left whole (a separate ESP with
        // room): nothing is missing that pacman knows of. The kernel is installed
        // again, by itself (all its files written anew, and indexed by pacman's hook).
        let groups = ["linux", "--"];
        let mut unindexed = healthy.clone();
        unindexed.push("/usr/lib/modules/7.3.9-arch1-1/kernel/fs/vfat.ko.zst=x");
        let (code, calls) = arch_root("unindexed", &unindexed, 9_000_000, "", PACMAN_REPAIR, &groups);
        assert_eq!(code, 0, "{calls}");
        assert!(calls.contains("-S|--noconfirm|linux|\n"), "{calls}");
        // The same with the index modprobe reads (`.bin`, written last) missing.
        unindexed.push("/usr/lib/modules/7.3.9-arch1-1/modules.dep=kernel/fs/vfat.ko.zst:\n");
        let (_, calls) = arch_root("half-indexed", &unindexed, 9_000_000, "", PACMAN_REPAIR, &groups);
        assert!(calls.contains("-S|--noconfirm|linux|\n"), "{calls}");
        unindexed.push("/usr/lib/modules/7.3.9-arch1-1/modules.dep.bin=x");
        let (_, calls) = arch_root("indexed", &unindexed, 9_000_000, "", PACMAN_REPAIR, &groups);
        assert!(!calls.contains("-S|--noconfirm|linux|"), "an indexed kernel is left alone: {calls}");
    }

    #[test]
    fn the_way_back_is_a_kernel_that_starts_and_not_the_one_running() {
        let two = || {
            whole_log("")
                .file("/usr/lib/modules/6.12.60-1-lts/pkgbase", "linux-lts\n")
                .file("/boot/vmlinuz-linux-lts", "x")
                .file("/boot/initramfs-linux-lts.img", "x")
        };
        let on_linux = two().file("/proc/sys/kernel/osrelease", "6.18.2-arch1-1\n");
        assert_eq!(way_back(&on_linux), Some(("linux-lts".to_string(), false)));
        // Started from linux-lts after linux failed (A05): not "choose linux-lts".
        let on_lts = two().file("/proc/sys/kernel/osrelease", "6.12.60-1-lts\n");
        assert_eq!(way_back(&on_lts), Some(("linux".to_string(), false)));
        // And linux not whole: nothing to choose but the one running, which is said.
        let broken = two().file("/proc/sys/kernel/osrelease", "6.12.60-1-lts\n").file("/boot/initramfs-linux.img", "");
        assert_eq!(way_back(&broken), None);
        assert_eq!(started_from_fallback(&broken).as_deref(), Some("linux-lts"));
        assert_eq!(started_from_fallback(&on_lts), None, "nothing missing: nothing to say");
    }

    /// Check again on a system whose source is broken said "the list has not been
    /// fetched yet" for ever, and never which source: the refresh names it, with the
    /// way to switch it off.
    #[test]
    fn a_refresh_that_stops_at_a_broken_source_names_it() {
        let mut host = demo_host(&platform("linux-x64-debian"))
            .file("/etc/apt/sources.list.d/extra-tools.list", "deb http://archive.ubuntu.com/ubuntu zena main\n");
        host.install_lines = vec![
            "Err:6 http://archive.ubuntu.com/ubuntu zena Release".to_string(),
            "  404  Not Found [IP: 185.125.190.83 80]".to_string(),
            "E: The repository 'http://archive.ubuntu.com/ubuntu zena Release' does not have a Release file."
                .to_string(),
        ];
        host.install_code = 100;
        let report = describe(&host, &platform("linux-x64-debian"));
        let told = refresh_lists(&host, &report, &mut |_| {}).unwrap_err().told("");
        assert!(told.detail.contains("extra-tools.list"), "{}", told.detail);
        assert!(matches!(told.action, crumpet_fetch::told::Action::SwitchOffSource(_)), "{told:?}");
    }

    #[test]
    fn the_records_of_packages_with_no_files_are_not_a_cut() {
        const FIND: &str = "find /var/lib/pacman/local -mindepth 2 -maxdepth 2 ( -name desc -o -name files ) -size 0";
        let lists = |path: &str| format!("sh -c gzip -dc \"$1\" 2>/dev/null | grep -q '^[.]/[^.]' sh {path}");
        let arch = |found: &str| {
            FakeHost::default()
                .file("/var/lib/pacman/local/base-3-2/desc", "%NAME%\nbase\n")
                .file("/var/lib/pacman/local/glibc-2.42-1/desc", "%NAME%\nglibc\n")
                .command(FIND, 0, found)
        };
        let base = "/var/lib/pacman/local/base-3-2";
        let meta = arch(&format!("{base}/files\n")).command(&lists(&format!("{base}/mtree")), 1, "");
        assert!(!pacman_records_emptied(&meta), "base has no files: its empty list is how it is");
        let glibc = "/var/lib/pacman/local/glibc-2.42-1";
        let cut = arch(&format!("{glibc}/files\n")).command(&lists(&format!("{glibc}/mtree")), 0, "");
        assert!(pacman_records_emptied(&cut), "glibc's list emptied while its mtree has files");
        assert!(pacman_records_emptied(&arch(&format!("{glibc}/desc\n"))), "an empty desc");
        let no_desc = FakeHost::default().file("/var/lib/pacman/local/linux-7.3.9.arch1-1/mtree", "x");
        assert!(pacman_records_emptied(&no_desc), "only an mtree left");
    }

    #[cfg(unix)]
    #[test]
    fn multilib_is_turned_on_by_its_own_two_lines_only() {
        let conf = "[options]\nArchitecture = auto\n\n[core]\nInclude = /etc/pacman.d/mirrorlist\n\n#[multilib-testing]\n#Include = /etc/pacman.d/mirrorlist\n\n#[multilib]\n#Include = /etc/pacman.d/mirrorlist\n\n# A comment the person wrote\n#[custom]\n#Server = file:///home/custompkgs\n";
        let files = [&*format!("/etc/pacman.conf={conf}")];
        let dir = std::env::temp_dir().join(format!("crumpet-multilib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("root");
        std::fs::create_dir_all(root.join("etc")).unwrap();
        std::fs::write(root.join("etc/pacman.conf"), conf).unwrap();
        let _ = files;
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            let pacman = bin.join("pacman");
            std::fs::write(&pacman, format!("#!/bin/sh\necho \"$*\" > '{}'\n", dir.join("ran").display())).unwrap();
            std::fs::set_permissions(&pacman, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
        let status = Command::new("sh")
            .args(["-c", &format!("umask 077; {MULTILIB_ON}")])
            .env("PATH", path)
            .env("CRUMPET_TEST_ROOT", &root)
            .status()
            .unwrap();
        let now = std::fs::read_to_string(root.join("etc/pacman.conf")).unwrap();
        let old = std::fs::read_to_string(root.join("etc/pacman.conf.crumpet-old")).unwrap();
        let ran = std::fs::read_to_string(dir.join("ran")).unwrap_or_default();
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(root.join("etc/pacman.conf")).unwrap().permissions().mode() & 0o777
        };
        let _ = std::fs::remove_dir_all(&dir);
        assert!(status.success());
        assert_eq!(mode, 0o644, "the person's own checks read it too, under any umask");
        assert_eq!(old, conf, "the file as it was, kept");
        assert_eq!(
            now,
            conf.replace("#[multilib]\n#Include", "[multilib]\nInclude"),
            "multilib's two lines and nothing else (not multilib-testing, not custom)"
        );
        assert_eq!(ran.trim(), "-Sy --noconfirm");
        assert!(
            crumpet_fetch::source::system::multilib_off(conf) && !crumpet_fetch::source::system::multilib_off(&now)
        );
    }

    #[test]
    fn kernels_are_grouped_with_their_own_modules() {
        let host = demo_host(&platform("linux-x64-arch"))
            .file("/usr/lib/modules/6.18.2-arch1-1/pkgbase", "linux\n")
            .file("/usr/lib/modules/6.12.60-1-lts/pkgbase", "linux-lts\n")
            .file("/var/lib/pacman/local/linux-6.18.2.arch1-1/desc", "%NAME%\nlinux\n\n%BASE%\nlinux\n")
            .file("/var/lib/pacman/local/linux-headers-6.18.2.arch1-1/desc", "%NAME%\nlinux-headers\n\n%BASE%\nlinux\n")
            .file(
                "/var/lib/pacman/local/nvidia-580.1-1/desc",
                "%NAME%\nnvidia\n\n%DEPENDS%\nlinux\nnvidia-utils=580.1\n",
            )
            .file(
                "/var/lib/pacman/local/zfs-linux-lts-2.3-1/desc",
                "%NAME%\nzfs-linux-lts\n\n%DEPENDS%\nlinux-lts=6.12.60-1\n",
            )
            .file(
                "/var/lib/pacman/local/linux-firmware-2026-1/desc",
                "%NAME%\nlinux-firmware\n\n%BASE%\nlinux-firmware\n",
            )
            .file("/var/lib/pacman/local/linux-lts-6.12.60-1/desc", "%NAME%\nlinux-lts\n\n%BASE%\nlinux-lts\n");
        assert_eq!(
            kernel_groups(&host),
            [vec!["linux", "linux-headers", "nvidia"], vec!["linux-lts", "zfs-linux-lts"]]
        );
        assert_eq!(
            kernel_group_args(&host),
            ["linux", "linux-headers", "nvidia", "--", "linux-lts", "zfs-linux-lts", "--"]
        );
    }

    /// The script itself, run by a real shell against a stand-in `pacman` and `df`:
    /// downloaded first, installed only while there is room.
    #[cfg(unix)]
    #[test]
    fn the_arch_update_script_downloads_then_measures_then_installs() {
        let run = |root_free_kb: u64, boot_own: bool, download_code: i32| {
            let dir = std::env::temp_dir()
                .join(format!("crumpet-archupdate-{root_free_kb}-{boot_own}-{download_code}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let bin = dir.join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            let log = dir.join("ran");
            let boot = if boot_own { "/boot" } else { "/" };
            let tools = [
                ("pacman", format!("#!/bin/sh\necho \"pacman $*\" >> '{}'\n[ \"$1\" = -Syuw ] && exit {download_code}\nexit 0\n", log.display())),
                ("df", format!("#!/bin/sh\necho 'Filesystem 1024-blocks Used Available Capacity Mounted on'\nif [ \"$2\" = /boot ]; then echo \"/dev/b 1 1 102400 1% {boot}\"; else echo \"/dev/r 1 1 {root_free_kb} 1% /\"; fi\n")),
            ];
            for (name, text) in tools {
                crate::test_program::a_program(&bin.join(name), &text);
            }
            let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
            let status = Command::new("sh")
                .args(["-c", PACMAN_UPDATE])
                .env("PATH", path)
                .env("CRUMPET_TEST_ROOT", &dir)
                .status()
                .unwrap();
            let ran = std::fs::read_to_string(&log).unwrap_or_default();
            let _ = std::fs::remove_dir_all(&dir);
            (status.code(), ran)
        };
        // Room enough: downloaded, then installed from what was downloaded.
        assert_eq!(
            run(4_000_000, false, 0),
            (Some(0), "pacman -Syuw --noconfirm\npacman -Qu\npacman -Qmq\npacman -Su --noconfirm\n".to_string())
        );
        // The system disk filled meanwhile: stopped before installing.
        assert_eq!(
            run(300_000, false, 0),
            (Some(ROOM_DROPPED), "pacman -Syuw --noconfirm\npacman -Qu\npacman -Qmq\n".to_string())
        );
        // A /boot of its own with 100 MB: too little for a new kernel.
        assert_eq!(run(4_000_000, true, 0).0, Some(ROOM_DROPPED));
        // /boot as a folder of the system's disk is not measured twice.
        assert_eq!(run(4_000_000, false, 0).0, Some(0));
        // The download failing ends it with pacman's own code.
        assert_eq!(
            run(4_000_000, false, 1),
            (Some(1), "pacman -Syuw --noconfirm\npacman -Qu\npacman -Qmq\n".to_string())
        );
    }
}
