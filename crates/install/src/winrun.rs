//! Windows programs on Linux, set up by the store so that they just run.
//!
//! A program made for Windows runs on Linux through Proton, Valve's build of Wine.
//! The store does not carry Proton itself. It fetches `umu-run`, the small launcher
//! Lutris and Heroic use (Open Wine Components, GPL-3.0, run as a program of its own),
//! and `umu-run` fetches Proton and the runtime it needs the first time it is used:
//! about 700 MB, once, shared by every Windows program.
//!
//! Each program gets a folder of its own under the store's Applications folder:
//!
//! ```text
//! Applications/Windows/.runner/umu-run      the launcher, checked against a pinned SHA-256
//! Applications/Windows/<app>/prefix/        its own Windows: nothing is shared between apps
//! Applications/Windows/<app>/run            what starts it; the app menu's entry runs this
//! Applications/Windows/.protons/            Proton-CachyOS, where it was chosen (see `protons`)
//! Applications/Windows/.settings            how Windows programs are run, in general
//! Applications/Windows/<app>/settings       and what this one program does differently
//! Applications/Windows/<app>/recipe         what its run recipe sets, where it has one
//! ```
//!
//! so removing the program is removing its folder. The folder is named after the app
//! (see [`folder_for_app`]) and is the app's for as long as it is installed: a newer
//! version is set up in the Windows the older one left, whatever its file is called.
//! A program that needs more than
//! Proton as it comes (a library put in first, one of its own switched off, a
//! setting written before it starts) gets that from a run recipe (see `runrecipe`),
//! found by its installer's name or address. Installing is: fetch the launcher
//! if it is not there, run the program's installer in its folder (without questions,
//! where the kind of installer is one that can be told to ask none), find what it
//! installed, and write `run`.
//!
//! [Run for real on Arch Linux on 2026-11-23 with umu-launcher 1.4.4 and
//! UMU-Proton 11.0: Notepad++'s installer was fetched, installed without a question,
//! and the program started from its launcher. That first time took about 670 MB of
//! downloads and 2.1 GB of disk. One program on one machine with no graphics card:
//! games, and installers that ask questions, have not been tried.]

use crate::install::stage::{Stage, Umu};
use crate::install::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::library::InstalledApp;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const UMU_VERSION: &str = "1.4.4";
pub const UMU_URL: &str =
    "https://github.com/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar";
/// The SHA-256 GitHub publishes for that file.
pub const UMU_SHA256: &str = "eb590691841f7fad3fc3ad8fd5db4ccb87849fe7948e62b28ece7a4ee48cc851";

/// The name of what starts an installed program, inside its folder.
const RUN: &str = "run";

/// Which Proton runs a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Proton {
    /// Not said: whatever the general choice is (and in general, the standard one).
    #[default]
    Unset,
    /// UMU-Proton, built from Valve's own: the steady choice.
    Standard,
    /// GE-Proton, a community build with newer fixes: some games need it.
    Ge,
    /// Proton-CachyOS, tuned by the makers of CachyOS (see `protons`). Where it is not here,
    /// a program runs on what it would without this.
    Cachyos,
}

/// The line that chooses Proton-CachyOS: from beside the Windows folders, wherever they are.
/// Only where it is there, or `umu-run` would start nothing.
const CACHYOS_LINE: &str = "[ -r \"$WINEPREFIX/../../.protons/cachyos/toolmanifest.vdf\" ] && export PROTONPATH=\"$WINEPREFIX/../../.protons/cachyos\"";

/// How Windows programs are run: in general, or what one program does differently.
/// What a program does not say, it takes from the general choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Choices {
    pub proton: Proton,
    /// Show MangoHud's figures (frames a second, temperatures) over the program.
    pub overlay: Option<bool>,
    /// Start it through GameMode, which asks the system for its full speed.
    pub gamemode: Option<bool>,
}

/// Where the general choices are kept.
pub fn general_choices(dirs: &Dirs) -> PathBuf {
    root(dirs).join(".settings")
}

/// Where one program's own choices are kept.
pub fn app_choices(folder: &Path) -> PathBuf {
    folder.join("settings")
}

impl Choices {
    /// The choices as lines the launcher reads: a few fixed lines, each of which the
    /// store wrote whole, so nothing a person types ever lands in them.
    fn lines(&self) -> String {
        let mut text = String::from("# Written by Crumpet Market. Change these in Crumpet Market's Settings.\n");
        match self.proton {
            Proton::Unset => {}
            Proton::Standard => text.push_str("unset PROTONPATH\n"), // (not shown)
            Proton::Ge => text.push_str("export PROTONPATH=GE-Proton\n"),
            Proton::Cachyos => text.push_str(&format!("{CACHYOS_LINE}\n")),
        }
        match self.overlay {
            None => {}
            Some(true) => text.push_str("export MANGOHUD=1\n"),
            Some(false) => text.push_str("unset MANGOHUD\n"), // (not shown)
        }
        match self.gamemode {
            None => {}
            Some(true) => text.push_str("CRUMPET_GAMEMODE=1\n"),
            Some(false) => text.push_str("CRUMPET_GAMEMODE=\n"),
        }
        text
    }

    /// Read them back from such a file. Lines that are not the store's are ignored.
    pub fn read(file: &Path) -> Choices {
        let mut choices = Choices::default();
        for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
            match line.trim() {
                "unset PROTONPATH" => choices.proton = Proton::Standard, // (not shown)
                "export PROTONPATH=GE-Proton" => choices.proton = Proton::Ge,
                CACHYOS_LINE => choices.proton = Proton::Cachyos,
                "export MANGOHUD=1" => choices.overlay = Some(true),
                "unset MANGOHUD" => choices.overlay = Some(false), // (not shown)
                "CRUMPET_GAMEMODE=1" => choices.gamemode = Some(true),
                "CRUMPET_GAMEMODE=" => choices.gamemode = Some(false),
                _ => {}
            }
        }
        choices
    }

    /// Keep them. Choices that say nothing leave no file.
    pub fn write(&self, file: &Path) -> Result<()> {
        if *self == Choices::default() {
            let _ = std::fs::remove_file(file);
            return Ok(());
        }
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(file, self.lines())?;
        Ok(())
    }

    /// These, with whatever they leave unsaid taken from `general`.
    pub fn over(self, general: Choices) -> Choices {
        Choices {
            proton: if self.proton == Proton::Unset { general.proton } else { self.proton },
            overlay: self.overlay.or(general.overlay),
            gamemode: self.gamemode.or(general.gamemode),
        }
    }
}

/// Where Windows programs and what runs them are kept.
pub fn root(dirs: &Dirs) -> PathBuf {
    dirs.applications.join("Windows")
}

/// The folder of one app's Windows. `here` is the library's entry for it, where it has
/// one: an app that has its Windows keeps it, by whatever name an earlier version of
/// the store gave the folder, since everything the program saved is in there. Any
/// other gets a folder named after its id, which no other app has: the sum at the end
/// tells apart ids that differ only in what a folder's name leaves out.
pub fn folder_for_app(dirs: &Dirs, id: &str, here: Option<&InstalledApp>) -> PathBuf {
    let has = here
        .filter(|entry| entry.store_managed)
        .and_then(|entry| folder_of(dirs, Path::new(entry.path.as_deref()?)))
        .filter(|folder| folder.is_dir());
    has.unwrap_or_else(|| {
        let id = id.to_ascii_lowercase();
        root(dirs).join(format!("{}-{}", as_folder(&id, 60), short_sum(&id)))
    })
}

/// A name as a folder's: small letters, digits, `-` and `.`, and no longer than `most`.
pub(crate) fn as_folder(name: &str, most: usize) -> String {
    let safe: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c.to_ascii_lowercase() } else { '-' })
        .take(most)
        .collect();
    safe.trim_matches(|c| c == '-' || c == '.').to_string()
}

pub(crate) fn short_sum(text: &str) -> String {
    use sha2::{Digest, Sha256};
    crumpet_fetch::http::hex(&Sha256::digest(text.as_bytes()))[..10].to_string()
}

/// The folder of a program known only by where it comes from: a game of GOG's, by
/// GOG's own name for its installer, which stays the same; or an install that does not
/// say which app it is for (see [`folder_for_app`] for one that does). A release on a
/// code host is its project, whatever the version. Any other address is a folder of
/// its own, by the whole of it: many programs' addresses end in the same word.
pub fn folder_for(dirs: &Dirs, url: &str) -> PathBuf {
    match url.starts_with("gog-game://") || project_of(url).is_some() {
        true => root(dirs).join(named_after(url)),
        false => root(dirs).join(format!("{}-{}", named_after(url), short_sum(url))),
    }
}

/// The parts of an address: its site, and what its slashes part.
fn parts_of(url: &str) -> Vec<&str> {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split(['/', '?', '#']).filter(|part| !part.is_empty()).collect()
}

/// The project a release file on a code host is of, with its site.
fn project_of(url: &str) -> Option<String> {
    match parts_of(url).as_slice() {
        [host, owner, repo, "releases", ..] | [host, owner, repo, "-", "releases", ..] => {
            Some(format!("{host}-{owner}-{repo}"))
        }
        _ => None,
    }
}

/// An address as the name of a folder: its project, or its site and its file. Every
/// program's folder had this name before folders were named after the app.
fn named_after(url: &str) -> String {
    let named = project_of(url).unwrap_or_else(|| match parts_of(url).as_slice() {
        [host, .., file] => format!("{host}-{}", file.rsplit_once('.').map_or(*file, |(stem, _)| stem)),
        _ => "app".to_string(),
    });
    as_folder(&named, 80)
}

/// Which run recipe the person chose for the program in `folder`, whose installer is
/// at `url`: `None` where they chose nothing. One chosen before folders were named
/// after the app is under the name its folder would have had.
pub fn chosen_recipe(dirs: &Dirs, folder: &Path, url: &str) -> Option<String> {
    use crumpet_fetch::runrecipe::chosen;
    chosen(&dirs.config, &key_of(folder)).or_else(|| chosen(&dirs.config, &named_after(url)))
}

/// Is this path what starts a Windows program the store set up, wherever its
/// Applications folder is? (See [`folder_of`], which knows where.)
pub(crate) fn is_launcher(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == RUN)
        && path.ancestors().nth(2).and_then(Path::file_name).is_some_and(|name| name == "Windows")
}

/// Is this file what starts a Windows program the store set up? Then its folder.
pub fn folder_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    let ours = folder.parent()? == root(dirs)
        && program.file_name().is_some_and(|name| name == RUN)
        && !folder.file_name()?.to_string_lossy().starts_with('.');
    ours.then(|| folder.to_path_buf())
}

/// The launcher, if it is here already: the store's own copy, else one the system has.
pub fn find_runner(dirs: &Dirs) -> Option<PathBuf> {
    let own = root(dirs).join(".runner").join("umu-run");
    if own.is_file() && may_be_run(&own) {
        return Some(own);
    }
    dirs.programs.iter().map(|dir| dir.join("umu-run")).find(|path| path.is_file())
}

/// One that was cut short as it was put in place, by an earlier version, may not be.
fn may_be_run(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(file).is_ok_and(|meta| meta.permissions().mode() & 0o100 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        true
    }
}

/// Which version the store's own copy of the launcher is, written beside it.
fn runner_version(dirs: &Dirs) -> PathBuf {
    root(dirs).join(".runner").join("umu-run.version") // (not shown)
}

/// The launcher to set a program up with: the one that is here, else it is fetched. The
/// store's own copy is fetched again where it is of an earlier version than this Crumpet
/// Market goes with; if that cannot be had, the one that is here does.
fn runner_to_install_with(
    http: &dyn Http,
    dirs: &Dirs,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    let Some(here) = find_runner(dirs) else { return fetch_runner(http, dirs, progress) };
    let own = here.starts_with(root(dirs));
    if !own || std::fs::read_to_string(runner_version(dirs)).is_ok_and(|is| is.trim() == UMU_VERSION) {
        return Ok(here);
    }
    match fetch_runner(http, dirs, progress) {
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Err(e) => {
            crate::install::journal::note(format!("What runs Windows programs could not be updated: {e}"));
            Ok(here)
        }
        newer => newer,
    }
}

/// Can Windows programs be set up here at all? The launcher is a Python program.
pub fn python(dirs: &Dirs) -> Option<PathBuf> {
    dirs.programs.iter().map(|dir| dir.join("python3")).find(|path| path.is_file())
}

/// Is Python missing for what runs Windows programs here? The store's own copy of the
/// launcher is a Python program, there or still to be fetched; a system's own brings its
/// Python along.
pub fn lacks_python(dirs: &Dirs) -> bool {
    let needs_it = |runner: PathBuf| {
        use std::io::Read;
        let mut start = Vec::new();
        let read = std::fs::File::open(&runner).and_then(|file| file.take(128).read_to_end(&mut start));
        let first = String::from_utf8_lossy(start.split(|byte| *byte == b'\n').next().unwrap_or_default()).to_string();
        let own = runner.starts_with(root(dirs));
        own && read.is_ok() && first.contains("python") // (not shown)
    };
    python(dirs).is_none() && find_runner(dirs).is_none_or(needs_it)
}

/// Fetch the launcher, check it is the file that was pinned, and put it in place.
pub fn fetch_runner(
    http: &dyn Http,
    dirs: &Dirs,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    let runner = fetch_runner_from(http, dirs, UMU_URL, UMU_SHA256, progress)?;
    // (Not written: it is fetched again next time, and works all the same.)
    let _ = std::fs::write(runner_version(dirs), UMU_VERSION);
    Ok(runner)
}

pub fn fetch_runner_from(
    http: &dyn Http,
    dirs: &Dirs,
    url: &str,
    sha256: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    let home = root(dirs).join(".runner");
    std::fs::create_dir_all(&home)?;
    let parcel = home.join("umu.tar");
    let actual = http.download(url, &parcel, progress)?;
    if !actual.eq_ignore_ascii_case(sha256) {
        let _ = std::fs::remove_file(&parcel);
        return Err(Error::DigestMismatch { expected: sha256.to_string(), actual });
    }
    // One file is wanted out of it, by its exact name; nothing else is written.
    // Whole, and allowed to run, before it has its name: programs may be starting by the
    // one that is there, and one that is cut short is never taken for the launcher.
    let coming = home.join("umu-run.coming"); // (not shown)
    let mut found = false;
    let mut archive = tar::Archive::new(std::fs::File::open(&parcel)?);
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.path()?.as_ref() == Path::new("umu/umu-run") && entry.header().entry_type().is_file() {
            let mut out = std::fs::File::create(&coming)?;
            std::io::copy(&mut entry, &mut out)?;
            out.sync_all()?;
            found = true;
            break;
        }
    }
    let _ = std::fs::remove_file(&parcel);
    if !found {
        return Err(Error::Parse("The launcher was not in the file that was fetched.".to_string()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&coming, std::fs::Permissions::from_mode(0o755))?;
    }
    let runner = home.join("umu-run");
    std::fs::rename(&coming, &runner)?;
    Ok(runner)
}

/// The kinds of installer that can be told to ask no questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installer {
    /// Nullsoft's (NSIS): `/S`.
    Nullsoft,
    /// Inno Setup: `/VERYSILENT` and friends.
    Inno,
    /// A Windows Installer package (.msi), which is not a program: Windows' own
    /// `msiexec` installs it, told `/qn` (no windows) and `/norestart`.
    Msi,
    /// Something else: it is run as it is, and may show its own windows.
    Unknown,
}

impl Installer {
    /// What tells it to install without asking.
    pub fn quiet(self) -> &'static [&'static str] {
        match self {
            Installer::Nullsoft => &["/S"],
            Installer::Inno => &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"],
            Installer::Msi => &["/qn", "/norestart"],
            Installer::Unknown => &[],
        }
    }

    /// What is run to install `file`, told `words`: the file itself, or for an .msi,
    /// Windows' own installer given the file where Proton's Windows sees it (its
    /// drive Z: is this system's `/`; a path starting with `/` would be read as one
    /// of msiexec's switches).
    pub fn command(self, file: &Path, words: &[&str]) -> (PathBuf, Vec<String>) {
        let words = words.iter().map(|word| word.to_string());
        match self {
            Installer::Msi => {
                let seen = format!("Z:{}", file.display()).replace('/', "\\");
                (PathBuf::from("msiexec"), ["/i".to_string(), seen].into_iter().chain(words).collect())
            }
            _ => (file.to_path_buf(), words.collect()),
        }
    }
}

/// How every Windows Installer package starts (the compound file it is kept in).
const MSI_MARK: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

const INNO_MARK: &[u8] = b"Inno Setup Setup Data"; // (not shown)

/// Which kind of installer a file is, from the marks each kind leaves in it. Only
/// the first part of the file is read: the marks are in the program, not its cargo.
pub fn installer_kind(file: &Path) -> Installer {
    use std::io::Read;
    let mut head = Vec::new();
    let Ok(opened) = std::fs::File::open(file) else { return Installer::Unknown };
    if opened.take(8 * 1024 * 1024).read_to_end(&mut head).is_err() {
        return Installer::Unknown;
    }
    let has = |mark: &[u8]| head.windows(mark.len()).any(|window| window == mark);
    let named_msi = file.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("msi"));
    if head.starts_with(&MSI_MARK) || (named_msi && !head.starts_with(b"MZ")) {
        Installer::Msi
    } else if has(b"Nullsoft.NSIS") || has(b"NullsoftInst") {
        Installer::Nullsoft
    } else if has(INNO_MARK) || has(b"JR.Inno.Setup") {
        Installer::Inno
    } else {
        Installer::Unknown
    }
}

/// What every Windows has from the start is nobody's app.
/// Folder names (not shown).
const NOT_APPS: &[&str] = &[
    "Internet Explorer",    // (not shown)
    "Windows Media Player", // (not shown)
    "Windows NT",           // (not shown)
    "Common Files",         // (not shown)
];

/// Every program in the places an installer puts one, inside a program's own Windows.
pub fn programs_in(prefix: &Path) -> HashSet<PathBuf> {
    fn walk(folder: &Path, depth: usize, found: &mut HashSet<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if depth > 0 && !NOT_APPS.contains(&name.as_str()) {
                    walk(&path, depth - 1, found);
                }
            } else if name.to_ascii_lowercase().ends_with(".exe") {
                found.insert(path);
            }
        }
    }
    let drive = prefix.join("drive_c");
    let mut found = HashSet::new();
    // (The third is where every installer from GOG puts its game.)
    const PLACES: [&str; 3] = [
        "Program Files",       // (not shown)
        "Program Files (x86)", // (not shown)
        "GOG Games",           // (not shown)
    ];
    // (Four down: the EA app is in "Electronic Arts/EA Desktop/13.847.2.6362/EA Desktop".)
    for place in PLACES {
        walk(&drive.join(place), 4, &mut found);
    }
    // Programs that install for one person only.
    if let Ok(people) = std::fs::read_dir(drive.join("users")) {
        for person in people.flatten() {
            walk(&person.path().join("AppData").join("Local").join("Programs"), 3, &mut found);
        }
    }
    found
}

/// The program an installer installed: of what is there now and was not before, the
/// one that is the app and not its helpers. Nearest the top of its folder first, then
/// the one whose name is most like the installer's, then the largest.
pub fn installed_program(before: &HashSet<PathBuf>, now: &HashSet<PathBuf>, installer: &str) -> Option<PathBuf> {
    const HELPERS: &[&str] = &["unins", "setup", "update", "crash", "helper", "redist", "install", "elevat", "report"];
    let mut fresh: Vec<&PathBuf> = now
        .iter()
        .filter(|path| !before.contains(*path))
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            !HELPERS.iter().any(|helper| name.contains(helper))
        })
        .collect();
    fresh.sort_by_key(|path| {
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        (path.components().count(), !alike(path, installer), std::cmp::Reverse(size), path.to_path_buf())
    });
    fresh.first().map(|path| path.to_path_buf())
}

/// Is a program named like the installer it may have come from?
fn alike(program: &Path, installer: &str) -> bool {
    let squash =
        |text: &str| -> String { text.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase() };
    // "7z2409-x64" is "7z": the letters and digits before the version begins.
    let wanted: String = {
        let stem = installer.rsplit_once('.').map_or(installer, |(stem, _)| stem).to_lowercase();
        let lead: String = stem.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        if lead.len() >= 2 {
            lead
        } else {
            squash(&stem).chars().take(2).collect()
        }
    };
    let name = squash(&program.file_stem().unwrap_or_default().to_string_lossy());
    !wanted.is_empty() && (name.starts_with(&wanted) || wanted.starts_with(&name))
}

/// What tells that a file was written again: its length, and when it last changed (on
/// Unix by the system's own note of that, which an installer that gives its files the
/// dates they had at their maker's does not set).
type Stamp = (u64, i128);

fn stamp(file: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(file).ok()?;
    #[cfg(unix)]
    let changed = {
        use std::os::unix::fs::MetadataExt;
        i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec())
    };
    #[cfg(not(unix))]
    let changed = meta
        .modified()
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|since| i128::try_from(since.as_nanos()).ok())
        .unwrap_or(0);
    Some((meta.len(), changed))
}

/// Is `program`, which a run recipe names, really a program that was installed in this
/// Windows: a file that lies inside it wherever its links lead, and is none of Windows'
/// own?
fn is_an_app(prefix: &Path, program: &Path) -> bool {
    let (Ok(drive), Ok(real)) = (prefix.join("drive_c").canonicalize(), program.canonicalize()) else { return false };
    let Ok(within) = real.strip_prefix(&drive) else { return false };
    let parts: Vec<String> = within.iter().map(|part| part.to_string_lossy().to_string()).collect();
    real.is_file()
        && crumpet_fetch::runrecipe::may_be_the_program(&format!("drive_c/{}", parts.join("/"))) // (not shown)
        && !parts.iter().any(|part| NOT_APPS.iter().any(|not| not.eq_ignore_ascii_case(part)))
}

/// The programs of a Windows as they were before an installer ran in it, and the one
/// its launcher started, where it had one: from these it is known what the installer
/// did, whether it is the program's first or puts a newer version over it.
struct Before {
    prefix: PathBuf,
    programs: HashMap<PathBuf, Option<Stamp>>,
    started: Option<PathBuf>,
    /// Was a program started from here before, wherever it lies?
    in_use: bool,
}

impl Before {
    fn of(folder: &Path) -> Before {
        let prefix = folder.join("prefix");
        // (Only one that was installed: a file that was the program itself lies beside
        // its Windows, and the newer file takes its place.)
        let started = started_by(folder).filter(|program| program.starts_with(&prefix) && program.is_file());
        let programs = programs_in(&prefix).into_iter().chain(started.clone());
        let programs = programs.map(|path| (path.clone(), stamp(&path))).collect();
        Before { prefix, programs, started, in_use: started_by(folder).is_some() }
    }

    fn untouched(&self, program: &Path) -> bool {
        self.programs.get(program).is_some_and(|was| was.is_some() && *was == stamp(program))
    }

    /// The program that `installer` put here or wrote again: how it is seen that it did
    /// its work.
    fn written(&self, installer: &str) -> Option<PathBuf> {
        let now = programs_in(&self.prefix);
        let untouched = now.iter().filter(|path| self.untouched(path)).cloned().collect();
        installed_program(&untouched, &now, installer)
    }

    /// The program to start now that `installer` has run. The one that was started
    /// before, where it was written again; one that is new, unless it lies deeper than
    /// that one (a newer version may bring a helper, and some keep one program at the
    /// top that starts whichever version is newest); else the one from before, as an
    /// installer may find nothing to change. With none from before, any that is there:
    /// an earlier try may have been cut short after it was put in place. (Not where the
    /// program was the file itself, with no installer: what else lies in its Windows is
    /// something it brought or needs, unless it is named like it.)
    fn program_after(&self, installer: &str) -> Option<PathBuf> {
        let started = self.started.as_ref().filter(|program| program.is_file());
        if let Some(program) = started.filter(|program| !self.untouched(program)) {
            return Some(program.clone());
        }
        let now = programs_in(&self.prefix);
        let known = self.programs.keys().cloned().collect();
        let deep = |path: &Path| path.components().count();
        let new = installed_program(&known, &now, installer)
            .filter(|new| started.is_none_or(|started| deep(new) <= deep(started)));
        // Two programs that an earlier version of the store put in one folder share one
        // launcher: the one being installed is started, not the other.
        let own = || {
            self.written(installer)
                .filter(|own| started.is_some_and(|started| alike(own, installer) && !alike(started, installer)))
        };
        let any = || {
            installed_program(&HashSet::new(), &now, installer)
                .filter(|any| !self.in_use || self.written(installer).is_some() || alike(any, installer))
        };
        new.or_else(own).or_else(|| started.cloned()).or_else(any)
    }
}

/// The program a folder's launcher starts, read back from its last line as
/// [`write_launcher_from`] writes it: `exec '<runner>' '<program>' ...`.
pub(crate) fn started_by(folder: &Path) -> Option<PathBuf> {
    launcher_words(folder).into_iter().nth(1).map(PathBuf::from)
}

/// Everything on that line: what runs the program, the program, and what it is told each
/// time. Nothing where there is no launcher, or it is not one the store wrote.
pub(crate) fn launcher_words(folder: &Path) -> Vec<String> {
    let words = std::fs::read_to_string(folder.join(RUN)).ok().and_then(|script| words_started(&script));
    words.filter(|words| words.len() >= 2).unwrap_or_default()
}

/// The words in single quotes on the last line of a script that starts something, as the store
/// writes them.
pub(crate) fn words_started(script: &str) -> Option<Vec<String>> {
    let mut rest = script.lines().last()?.strip_prefix("exec ")?;
    let mut words = Vec::new();
    while let Some(quoted) = rest.trim_start().strip_prefix('\'') {
        rest = quoted;
        let mut word = String::new();
        loop {
            let (part, after) = rest.split_once('\'')?;
            word.push_str(part);
            // A quote inside the word: closed, the quote by itself, opened again.
            match after.strip_prefix("\\''") {
                Some(more) => {
                    word.push('\'');
                    rest = more;
                }
                None => {
                    rest = after;
                    break;
                }
            }
        }
        words.push(word);
    }
    Some(words)
}

/// What a run of the launcher is told: whose Windows this is, and to apply no
/// game-specific fixes (this is a program, not a game the fixes know).
fn told(prefix: &Path) -> [(&'static str, String); 2] {
    [("WINEPREFIX", prefix.display().to_string()), ("GAMEID", "umu-default".to_string())]
}

/// What a run recipe adds to that, each as a name and a value: which game this is
/// to the fixes Proton shares with Lutris and Heroic, the libraries it overrides,
/// its settings, and the Proton it asks for.
pub fn told_by(recipe: &crumpet_fetch::runrecipe::RunRecipe) -> Vec<(String, String)> {
    let mut said: Vec<(String, String)> = Vec::new();
    if let Some(umu) = &recipe.umu {
        said.push(("GAMEID".to_string(), umu.id.clone()));
        if !umu.store.is_empty() {
            said.push(("STORE".to_string(), umu.store.clone()));
        }
    }
    if !recipe.overrides.is_empty() {
        said.push(("WINEDLLOVERRIDES".to_string(), recipe.overrides_setting()));
    }
    said.extend(recipe.environment.iter().map(|(name, value)| (name.clone(), value.clone())));
    if recipe.proton.as_deref() == Some("ge") {
        said.push(("PROTONPATH".to_string(), "GE-Proton".to_string()));
    }
    said
}

/// The name a program's folder goes by, which is what its choice of recipe is kept under.
pub fn key_of(folder: &Path) -> String {
    folder.file_name().unwrap_or_default().to_string_lossy().to_string()
}

/// The id of the run recipe a program was last set up with, if it was with one.
pub fn recipe_of(folder: &Path) -> Option<String> {
    let text = std::fs::read_to_string(recipe_file(folder)).ok()?;
    let id = text.lines().next()?.split('"').nth(1)?;
    (!id.is_empty()).then(|| id.to_string())
}

/// The person chose another recipe, or none, for a program that is installed: what
/// the recipe sets, and what the program is told, changes from its next start. What a
/// recipe puts into its Windows (pieces, files) is put there when it is installed, so for
/// those it is installed again: see [`needs_installing`].
pub fn set_recipe(folder: &Path, recipe: Option<&crumpet_fetch::runrecipe::RunRecipe>) -> Result<()> {
    if let [runner, program, told @ ..] = launcher_words(folder).as_slice() {
        // (A game of GOG's says itself what it is told, and from which folder it is
        // started: that stays, as it does when it is installed.)
        let script = std::fs::read_to_string(folder.join(RUN))?;
        let says_itself = script.lines().any(|line| line.starts_with("cd "));
        let arguments = recipe.map(|recipe| recipe.arguments.as_slice()).unwrap_or_default();
        // (Nor is a program told what a recipe says of another one.)
        let of_another = recipe.is_some_and(|recipe| names_another(folder, recipe));
        if !says_itself && !of_another && told != arguments {
            write_launcher_with(folder, Path::new(runner), Path::new(program), arguments)?;
        }
    }
    match recipe {
        Some(recipe) => write_recipe(folder, recipe),
        None => match std::fs::remove_file(recipe_file(folder)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
    }
}

/// The person chose this recipe for a program that is installed: must it be installed
/// again for all of the recipe to hold? It must where the recipe puts something into its
/// Windows, or names another program than the one that is started now.
pub fn needs_installing(folder: &Path, recipe: Option<&crumpet_fetch::runrecipe::RunRecipe>) -> bool {
    recipe.is_some_and(|recipe| {
        !recipe.winetricks.is_empty() || !recipe.files.is_empty() || names_another(folder, recipe)
    })
}

/// Does a recipe name another program than the one that is started now?
fn names_another(folder: &Path, recipe: &crumpet_fetch::runrecipe::RunRecipe) -> bool {
    recipe.program.as_ref().is_some_and(|path| started_by(folder) != Some(folder.join("prefix").join(path)))
}

/// Where it is kept which game a program is, to the fixes Proton shares with Lutris
/// and Heroic (see `umu`), for its launcher to read. Read before its run recipe, so
/// that a recipe which names the game has the last word.
pub fn game_file(folder: &Path) -> PathBuf {
    folder.join("game") // (not shown)
}

/// Say which game a program is (its number in the umu database, and the store it
/// came from as the database names it), or with `None` that it is none known. Both
/// are checked before they are written where a shell reads them.
pub fn set_game(folder: &Path, game: Option<(&str, &str)>) -> Result<()> {
    match game {
        Some((id, store)) if crate::umu::id_ok(id) && crate::umu::store_ok(store) => {
            let text = format!(
                "# Written by Crumpet Market: which game this is in the umu database.\nexport GAMEID='{id}'\nexport STORE='{store}'\n"
            );
            std::fs::write(game_file(folder), text)?;
            Ok(())
        }
        Some(_) => Err(Error::Unsupported("That is not a game's number in the umu database.".to_string())),
        None => match std::fs::remove_file(game_file(folder)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
    }
}

/// Where what a program's run recipe sets is kept, for its launcher to read.
pub fn recipe_file(folder: &Path) -> PathBuf {
    folder.join("recipe")
}

/// Write what a run recipe sets beside the program, as lines its launcher reads
/// each time it starts. Written by the store from values it has checked, each in
/// single quotes, inside which nothing has a meaning.
pub fn write_recipe(folder: &Path, recipe: &crumpet_fetch::runrecipe::RunRecipe) -> Result<()> {
    let mut text =
        format!("# Written by Crumpet Market from the run recipe \"{}\". Rewritten on every install.\n", recipe.id);
    // A recipe that names the game and no store means no store: one written down
    // for the game before (see `set_game`) is not to go with another game's number.
    if recipe.umu.as_ref().is_some_and(|umu| umu.store.is_empty()) {
        text.push_str("unset STORE\n");
    }
    for (name, value) in told_by(recipe) {
        text.push_str(&format!("export {name}='{}'\n", value.replace('\'', "'\\''")));
    }
    std::fs::write(recipe_file(folder), text)?;
    Ok(())
}

/// The Proton a program is run on where the person chose one that is not the standard
/// one: from the program's own choices, else the general ones.
pub fn proton_for(folder: &Path) -> Option<&'static str> {
    match proton_used(folder).0 {
        Proton::Ge => Some("GE-Proton"),
        Proton::Cachyos => Some(crate::protons::CACHYOS),
        _ => None,
    }
}

fn proton_chosen(folder: &Path) -> Proton {
    let general = folder.parent().map(|root| Choices::read(&root.join(".settings"))).unwrap_or_default();
    Choices::read(&app_choices(folder)).over(general).proton
}

/// The one it runs on, and where that is for one that `umu-run` does not fetch itself. Where
/// such a one is not here, it is what was chosen in general, as in the program's launcher.
fn proton_used(folder: &Path) -> (Proton, Option<PathBuf>) {
    match (proton_chosen(folder), folder.parent()) {
        (Proton::Cachyos, Some(root)) => match crate::protons::in_use(root) {
            Some(here) => (Proton::Cachyos, Some(here)),
            None => match Choices::read(&root.join(".settings")).proton {
                Proton::Cachyos => (Proton::Unset, None),
                general => (general, None),
            },
        },
        (chosen, _) => (chosen, None),
    }
}

/// Give a run the Proton the person chose for the program in `folder`, over whatever its
/// run recipe says, as its launcher does: the standard one is having said none.
fn on_the_chosen_proton(command: &mut std::process::Command, folder: &Path) {
    match proton_used(folder) {
        (Proton::Standard, _) => drop(command.env_remove("PROTONPATH")),
        (Proton::Ge, _) => drop(command.env("PROTONPATH", "GE-Proton")),
        (Proton::Cachyos, Some(here)) => drop(command.env("PROTONPATH", here)),
        (Proton::Unset | Proton::Cachyos, _) => {}
    }
}

/// Open one of Windows' own tools in a program's Windows, without waiting for it:
/// `winecfg`, its settings. Only tools the store names.
pub fn open_tool(dirs: &Dirs, folder: &Path, tool: &str) -> Result<()> {
    if tool != "winecfg" {
        return Err(Error::Unsupported(format!("\"{tool}\" is not a tool this opens")));
    }
    let runner = find_runner(dirs)
        .ok_or_else(|| Error::Unsupported("What runs Windows programs is not on this device.".to_string()))?;
    let prefix = folder.join("prefix");
    let mut command = std::process::Command::new(runner);
    crate::install::cache_back(&mut command);
    // (Told what the program is told, which game it is and what its recipe sets, so that
    // it is the same Windows, by the same Proton, that is looked at.)
    command.arg(tool).envs(told(&prefix)).envs(kept_beside(folder)).stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    on_the_chosen_proton(&mut command, folder);
    command.spawn().map(|_| ()).map_err(|e| Error::Unsupported(format!("It could not be opened: {e}")))
}

/// Run a Windows program and wait for it, giving up (and stopping it) when
/// `keep_going` says so. What it printed last is kept for the reason it failed.
pub fn run(
    runner: &Path,
    prefix: &Path,
    program: &Path,
    args: &[&str],
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    run_until(runner, prefix, program, args, keep_going, &mut || false)
}

/// Ask what is running Windows programs to stop, and make it if it will not: asked,
/// it takes everything it started with it.
fn stop(child: &mut std::process::Child) {
    let asked = std::process::Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(if asked { 10 } else { 0 });
    while std::time::Instant::now() < until {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The same, and also done when `finished` says the program's work is over although
/// something it started is still running (an installer that leaves a window of
/// Windows' own open behind it would otherwise be waited for forever).
pub fn run_until(
    runner: &Path,
    prefix: &Path,
    program: &Path,
    args: &[&str],
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
    finished: &mut dyn FnMut() -> bool,
) -> Result<()> {
    run_with(runner, prefix, program, args, &[], keep_going, finished)
}

/// The same, told also what the program's run recipe sets (see [`told_by`]).
pub fn run_with(
    runner: &Path,
    prefix: &Path,
    program: &Path,
    args: &[&str],
    recipe_says: &[(String, String)],
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
    finished: &mut dyn FnMut() -> bool,
) -> Result<()> {
    std::fs::create_dir_all(prefix)?;
    let log = prefix.with_extension("log");
    let said = std::fs::File::create(&log)?;
    let mut command = std::process::Command::new(runner);
    crate::install::cache_back(&mut command)
        .arg(program)
        .args(args)
        .envs(told(prefix))
        // What its run recipe sets, over that; and then the Proton the person
        // chose, over the recipe's: the same it will run on afterwards.
        .envs(recipe_says.iter().map(|(name, value)| (name.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(said.try_clone()?)
        .stderr(said);
    if let Some(folder) = prefix.parent() {
        on_the_chosen_proton(&mut command, folder);
    }
    let mut child = command
        .spawn()
        .map_err(|e| Error::Unsupported(format!("What runs Windows programs could not be started: {e}")))?;
    // The first time, it fetches Proton and what Proton needs before the program runs.
    let mut umu = Umu::new(match program == Path::new("winetricks") {
        true => Stage::AddingPieces,
        false => Stage::Installing,
    });
    loop {
        umu.look(&log, child.id());
        match child.try_wait()? {
            Some(status) if status.success() => return Ok(()),
            Some(_) => {
                let text = std::fs::read_to_string(&log).unwrap_or_default();
                let last = text.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("it said nothing");
                let last: String = last.chars().take(200).collect();
                return Err(Error::Unsupported(format!("The Windows program did not finish: {last}")));
            }
            None if !keep_going(0, None) => {
                stop(&mut child);
                return Err(Error::Cancelled);
            }
            None if finished() => {
                stop(&mut child);
                return Ok(());
            }
            None => std::thread::sleep(std::time::Duration::from_millis(200)),
        }
    }
}

/// Put in the pieces a recipe names: all at once, which takes the least time. winetricks
/// stops at the first that it cannot have (some come from one old server only), and the
/// others would be missing for it: then each is put in by itself, and what cannot be had is
/// left out and written in the log. The program is not installed only when none can be had,
/// or when WebView2 cannot: what asks for it signs in in it, and shows an empty window.
/// [Seen 2026-12-29: web.archive.org, the only place for `msls31`, answered "too many
/// requests", and Battle.net could not be installed at all.]
fn put_in_pieces(pieces: &[String], prefix: &Path, run: &mut dyn FnMut(&[&str]) -> Result<()>) -> Result<()> {
    // What is in there from an earlier install is not put in again: umu stops at a piece
    // that winetricks has written down as done.
    let done = |piece: &str| {
        let written = std::fs::read_to_string(prefix.join("winetricks.log")).unwrap_or_default();
        written.lines().any(|line| line.trim() == piece)
    };
    let to_put_in: Vec<&str> = pieces.iter().map(String::as_str).filter(|piece| !done(piece)).collect();
    if to_put_in.is_empty() {
        return Ok(());
    }
    let stopped = match run(&to_put_in) {
        Err(e) if !matches!(e, Error::Cancelled) && to_put_in.len() > 1 => e,
        Err(e) if !matches!(e, Error::Cancelled) && to_put_in.len() < pieces.len() && to_put_in != ["webview2"] => {
            crate::install::journal::note(format!("Left out {}: {e}", to_put_in[0])); // (not shown)
            return Ok(());
        }
        over => return over,
    };
    let mut any = to_put_in.len() < pieces.len();
    for piece in to_put_in {
        if done(piece) {
            any = true;
            continue;
        }
        match run(&[piece]) {
            Ok(()) => any = true,
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) if piece == "webview2" => return Err(e),
            Err(e) => crate::install::journal::note(format!("Left out {piece}: {e}")), // (not shown)
        }
    }
    match any {
        true => Ok(()),
        false => Err(stopped),
    }
}

/// The licences of what a recipe puts in that are not among those the person accepted.
fn owed_by(recipe: &crumpet_fetch::runrecipe::RunRecipe, accepted: &[String]) -> Vec<String> {
    recipe
        .winetricks
        .iter()
        .map(|piece| crumpet_fetch::agreements::of_winetricks(piece))
        .filter(|agreement| !accepted.contains(&agreement.key))
        .map(|agreement| agreement.name)
        .collect()
}

/// Write what starts an installed program: a small script, so that the app menu, the
/// store's Open button and a terminal all start it the same way.
pub fn write_launcher(folder: &Path, runner: &Path, program: &Path) -> Result<PathBuf> {
    write_launcher_with(folder, runner, program, &[])
}

/// The same, for a program that is told something each time it starts (by its run
/// recipe): those words come before whatever the person passes.
pub fn write_launcher_with(folder: &Path, runner: &Path, program: &Path, arguments: &[String]) -> Result<PathBuf> {
    write_launcher_from(folder, runner, program, arguments, None)
}

/// The same, for a program that must be started from a folder of its own (`from`): it
/// reads files beside itself by names that only mean something there.
pub fn write_launcher_from(
    folder: &Path,
    runner: &Path,
    program: &Path,
    arguments: &[String],
    from: Option<&Path>,
) -> Result<PathBuf> {
    write_launcher_around(folder, runner, program, arguments, from, &[])
}

/// The same, for a program that looks for something in what is set around it (`around`:
/// each a name and what it is).
pub fn write_launcher_around(
    folder: &Path,
    runner: &Path,
    program: &Path,
    arguments: &[String],
    from: Option<&Path>,
    around: &[(String, String)],
) -> Result<PathBuf> {
    let script = launcher_text(folder, runner, program, arguments, from, around);
    let path = folder.join(RUN);
    std::fs::write(&path, script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(path)
}

/// What that script says.
pub(crate) fn launcher_text(
    folder: &Path,
    runner: &Path,
    program: &Path,
    arguments: &[String],
    from: Option<&Path>,
    around: &[(String, String)],
) -> String {
    // Inside single quotes nothing has a meaning but the quote itself.
    let quoted = |path: &Path| format!("'{}'", path.display().to_string().replace('\'', "'\\''"));
    let prefix = folder.join("prefix");
    let mut script = String::from("#!/bin/sh\n# Written by Crumpet Market: starts a Windows program through Proton.\n");
    script.push_str("CRUMPET_GAMEMODE=\n");
    // Whose Windows this is, first; then which game it is, where that is known;
    // then what its run recipe sets, where it has one; then how it is run: the general choices, and this program's own over
    // them. So the person's choice of Proton stands over a recipe's. Read each time
    // it starts, so that a change in Settings needs nothing rewritten.
    for (name, value) in told(&prefix) {
        script.push_str(&format!("export {name}={}\n", quoted(Path::new(&value))));
    }
    for (name, value) in around {
        script.push_str(&format!("export {name}={}\n", quoted(Path::new(value))));
    }
    let general = folder.parent().map(|root| root.join(".settings")).unwrap_or_default();
    for choices in [game_file(folder), recipe_file(folder), general, app_choices(folder)] {
        script.push_str(&format!("[ -r {0} ] && . {0}\n", quoted(&choices)));
    }
    if let Some(from) = from {
        script.push_str(&format!("cd {} || exit 1\n", quoted(from)));
    }
    let told_each_time: String = arguments.iter().map(|word| format!(" {}", quoted(Path::new(word)))).collect();
    let start = format!("{} {}{told_each_time} \"$@\"", quoted(runner), quoted(program));
    script.push_str("if [ \"$CRUMPET_GAMEMODE\" = 1 ] && command -v gamemoderun >/dev/null 2>&1; then\n");
    script.push_str(&format!("    exec gamemoderun {start}\nfi\n"));
    script.push_str(&format!("exec {start}\n"));
    script
}

/// What starts the program set up in this folder.
pub fn launcher_of(folder: &Path) -> PathBuf {
    folder.join(RUN)
}

/// What starts another program of the same Windows, `program`, exactly as the one set up in
/// `folder` is started: its Proton, its settings and the words it is always told. (A
/// launcher is often started by a small program of its own, which does not pass on which
/// game was asked for.) With no `program`, the one that was set up.
///
/// It is let in beside what is running there already: Proton otherwise holds a start back,
/// saying nothing, until everything in that Windows has ended, and a launcher stays open
/// for days. (Battle.net on Arch, 2026-12-24: the second game asked for was held back;
/// so started, it reached the Battle.net that was open.)
pub fn launcher_for(folder: &Path, program: Option<&Path>) -> Result<PathBuf> {
    let script = std::fs::read_to_string(folder.join(RUN))?;
    // Both paths stand in single quotes, below the same folder.
    let start = format!("'{}/", folder.join("prefix").display());
    let wanted = program.map(|program| format!("'{}'", program.display())).unwrap_or_default();
    let known = wanted.matches('\'').count() == 2;
    let line = |line: &str| -> String {
        let other = (known && line.trim_start().starts_with("exec ")).then(|| line.find(&start)).flatten();
        match other.and_then(|at| line[at + 1..].find('\'').map(|end| (at, at + 1 + end))) {
            Some((at, end)) => format!("{}{wanted}{}", &line[..at], &line[end + 1..]),
            None => line.to_string(),
        }
    };
    let mut lines: Vec<String> = script.lines().map(line).collect();
    // (Last before it starts, so that nothing read on the way says otherwise.)
    let at = lines.iter().position(|line| line.starts_with("if [ ")).unwrap_or(1);
    lines.insert(at, "export PROTON_VERB=run".to_string());
    let path = folder.join("open-game");
    // (Put in place whole: a second press may be starting it.)
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let part = folder.join(format!("open-game.{}-{count}", std::process::id())); // (not shown)
    std::fs::write(&part, lines.join("\n") + "\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&part, &path)?;
    Ok(path)
}

/// How often an installer's folder is looked at, and how long nothing may change in
/// it before the installing is taken to be over.
const SETTLE_LOOK: std::time::Duration = std::time::Duration::from_secs(5);
const SETTLED_AFTER: std::time::Duration = std::time::Duration::from_secs(45);

/// How much an installer has written below a folder: the sizes of its files and how many
/// there are, as one number that changes when anything is written. Links are not followed.
///
/// What a program writes as it runs is left out: its logs, the small files of its caches and,
/// unless the program itself is there (`at_home`), what it keeps for the person. Of that,
/// only what is large in the folder installers unpack in counts: a page that is open leaves
/// small files there every few seconds. (Large ones in a folder called a cache do count:
/// installers keep their parts in one, "Package Cache", and a program may be called that.) An installer that opens what it installed (Battle.net's and
/// the EA app's do) would otherwise not be over until the person closed it.
fn written(folder: &Path, at_home: bool, depth: usize) -> u64 {
    written_in(folder, at_home, false, depth)
}

/// `passing`: below a folder where only what is large counts.
fn written_in(folder: &Path, at_home: bool, passing: bool, depth: usize) -> u64 {
    if depth > 24 {
        return 0;
    }
    const LARGE: u64 = 1 << 20;
    let kept = !at_home
        && ["Local", "Roaming", "LocalLow"].iter().any(|name| folder.ends_with(Path::new("AppData").join(name))); // (not shown)
    let mut total = 0u64;
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let name = entry.file_name().to_string_lossy().to_lowercase();
        // (The last is where the engine in most launchers' windows fetches its own parts,
        // beside the programs: "chrome_BITS_1248_1941187043".)
        let running = name.ends_with(".log") || (kind.is_dir() && (name == "logs" || name.starts_with("chrome_bits")));
        if running || (kept && name != "temp") {
            continue;
        }
        if kind.is_dir() {
            let passing = passing || name.contains("cache") || (!at_home && name == "appdata");
            total = total.wrapping_add(written_in(&entry.path(), at_home, passing, depth + 1));
        } else if kind.is_file() {
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            if !passing || size >= LARGE {
                total = total.wrapping_add(size).wrapping_add(1);
            }
        }
    }
    total
}

/// What a Windows program is set up with in `folder`, before anything of it is fetched: the
/// launcher, got where it is not here and said to be out of reach where this device cannot
/// run it, and the Proton the person chose.
pub(crate) fn get_ready(
    folder: &Path,
    http: &dyn Http,
    dirs: &Dirs,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    if lacks_python(dirs) {
        return Err(crate::said::windows_needs_python());
    }
    crate::install::stage::on(Stage::GettingReady);
    let runner = runner_to_install_with(http, dirs, progress)?;
    // The Proton the person chose, where `umu-run` does not fetch that one itself. Without
    // it, the program is set up on the one it would have otherwise.
    if proton_chosen(folder) == Proton::Cachyos {
        let mut coming = |done: u64, total: Option<u64>| {
            crate::install::stage::on(Stage::DownloadingProton(done));
            progress(done, total)
        };
        match crate::protons::put_in(http, dirs, &mut coming) {
            Ok(_) => {}
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => crate::install::journal::note(format!("{} could not be had: {e}", crate::protons::CACHYOS)),
        }
        crate::install::stage::on(Stage::GettingReady);
    }
    Ok(runner)
}

/// Set a downloaded Windows installer up as an app: the whole of it, start to finish.
/// Returns what starts the app. In the folder its address gives (see [`folder_for`]).
pub fn install(
    http: &dyn Http,
    dirs: &Dirs,
    url: &str,
    installer: &Path,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    install_in(&folder_for(dirs, url), http, dirs, url, installer, accepted, progress)
}

/// The same, in `folder` (see [`folder_for_app`]). Where the program is there already,
/// this version is put over it in the same Windows, and nothing else there is touched.
pub fn install_in(
    folder: &Path,
    http: &dyn Http,
    dirs: &Dirs,
    url: &str,
    installer: &Path,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    let runner = get_ready(folder, http, dirs, progress)?;
    let prefix = folder.join("prefix");
    std::fs::create_dir_all(&prefix)?;
    let before = Before::of(folder);
    let kind = installer_kind(installer);
    let name = installer.file_name().unwrap_or_default().to_string_lossy().to_string();
    // What is known about getting this program to work, if anything is: its run
    // recipe, the person's own first. Its settings are kept beside the program, its
    // files written, and the pieces it names put in, all before the installer runs.
    // Which one, where several fit: what the person chose for this program on its
    // page; else their own; else one that enough people on this kind of system say
    // works. One without that weight waits to be chosen.
    // (The shared list as its page read it: where it cannot be fetched now, the one that
    // last worked.)
    let kept = dirs.cache.join("run-recipes-kept.json"); // (not shown)
    let own = dirs.config.join("run-recipes");
    let offered = crumpet_fetch::runrecipe::offers_kept(http, &own, Some(&kept), &name, url);
    let chosen = chosen_recipe(dirs, folder, url);
    // Never another than the one they chose, unasked.
    if chosen.as_ref().is_some_and(|id| !id.is_empty() && !offered.iter().any(|offer| offer.recipe.id == *id)) {
        return Err(crumpet_fetch::told::Told::new("The run recipe you chose can't be found.")
            .detail(
                "It is not on the list any more, or the list could not be read. Try again, or choose another recipe, or none, on the program's page.",
            )
            .into());
    }
    let system = crumpet_fetch::runrecipe::system_here();
    let picked = crumpet_fetch::runrecipe::pick(&offered, chosen.as_deref(), &system);
    // A launcher's own, which nobody chose nor enough people spoke for: where its licences
    // were not asked about (the command line asks nothing), it is done without, as before.
    // Where the program here was set up by it, its settings and words stay, and only the
    // pieces are left out: without them Battle.net's sign-in window is empty after an update.
    let only_ours = chosen.is_none()
        && picked.is_some_and(|offer| {
            offer.is_the_launchers(&system) && !offer.record.as_ref().is_some_and(|record| record.enough(&system))
        });
    let mut recipe = picked.map(|offer| offer.recipe.clone());
    if let Some(theirs) = recipe.as_mut().filter(|recipe| only_ours && !owed_by(recipe, accepted).is_empty()) {
        // (Once set up: a first try that failed leaves the recipe's name behind too.)
        let followed = is_set_up(folder) && recipe_of(folder).as_deref() == Some(theirs.id.as_str());
        let what = if followed { "pieces" } else { "run recipe" }; // (not shown)
        let note = format!("Left out {}'s {what}: licences not accepted", theirs.name); // (not shown)
        crate::install::journal::note(note);
        theirs.winetricks.retain(|piece| {
            let agreement = crumpet_fetch::agreements::of_winetricks(piece);
            accepted.contains(&agreement.key)
        });
        if !followed {
            recipe = None;
        }
    }
    let recipe_says = recipe.as_ref().map(told_by).unwrap_or_default();
    // The files it writes: the person's own recipe, or one they chose, says what is in them
    // each time; by any other, what is there already is the person's by now.
    let keeps_files = chosen.is_none() && !picked.is_some_and(|offer| offer.own);
    // Its pieces are put in without their licences being shown (winetricks is told
    // to be quiet): only those the person accepted, on the app's page, where each is
    // named with where to read it. None is ever accepted for them unseen.
    if let Some(recipe) = &recipe {
        let owed = owed_by(recipe, accepted);
        if !owed.is_empty() {
            // [The button to open its page is owed: what is set up here knows the
            // installer's address, not the app's id.]
            return Err(crumpet_fetch::told::Told::new(
                "Open its page to install it: its licences are shown there first.",
            )
            .detail(format!(
                "What this program needs comes with licences you have not accepted yet: {}.",
                owed.join("; ")
            ))
            .into());
        }
    }
    match &recipe {
        Some(recipe) => {
            crate::install::journal::note(format!("Following the run recipe for {}.", recipe.name));
            write_recipe(folder, recipe)?;
            crumpet_fetch::runrecipe::write_files(recipe, &prefix, keeps_files)?;
            if !recipe.winetricks.is_empty() {
                crate::install::journal::note(format!(
                    "Putting in what it needs first: {}.",
                    recipe.winetricks.join(", ")
                ));
                put_in_pieces(&recipe.winetricks, &prefix, &mut |pieces: &[&str]| {
                    run_with(&runner, &prefix, Path::new("winetricks"), pieces, &recipe_says, progress, &mut || false)
                })?;
            }
        }
        // None any more (it had one at an earlier install): nothing of it is left to be read.
        None => {
            let _ = std::fs::remove_file(recipe_file(folder));
        }
    }
    // The program its recipe names, as it is before the installer runs: it is started only
    // where the installer brought it (see below).
    let named = recipe.as_ref().and_then(|recipe| recipe.program.as_ref()).map(|path| prefix.join(path));
    let named_was = named.as_deref().and_then(stamp);
    // Some installers finish their work and leave something of Windows' own running,
    // which would be waited for forever. Once a program has appeared (or, for a newer
    // version of one that is here, been written again) and nothing has been written
    // for a while, the installing is over.
    let mut last_look = std::time::Instant::now();
    let mut still: Option<(u64, std::time::Instant)> = None;
    let mut finished = || {
        if last_look.elapsed() < SETTLE_LOOK {
            return false;
        }
        last_look = std::time::Instant::now();
        let Some(program) = before.written(&name) else {
            still = None;
            return false;
        };
        let drive = prefix.join("drive_c");
        let size = written(&drive, program.starts_with(drive.join("users")), 0);
        match still {
            Some((same, since)) if same == size => since.elapsed() >= SETTLED_AFTER,
            _ => {
                still = Some((size, std::time::Instant::now()));
                false
            }
        }
    };
    // What the installer is told: what its recipe says, else what its kind takes.
    let asked: Vec<&str> = match recipe.as_ref().and_then(|recipe| recipe.installer_arguments.as_ref()) {
        Some(words) => words.iter().map(String::as_str).collect(),
        None => kind.quiet().to_vec(),
    };
    let (program, told) = kind.command(installer, &asked);
    let told: Vec<&str> = told.iter().map(String::as_str).collect();
    run_with(&runner, &prefix, &program, &told, &recipe_says, progress, &mut finished)?;
    // Where its recipe says the program is, when the installer put it there (or it is what
    // was started before, and there was nothing to change); else what the installer left
    // (see `Before::program_after`). Anything else that lies there is not the program.
    let was = started_by(folder);
    let brought = |path: &PathBuf| {
        is_an_app(&prefix, path) && (stamp(path) != named_was || before.started.as_ref() == Some(path))
    };
    let arguments = recipe.as_ref().map(|recipe| recipe.arguments.clone()).unwrap_or_default();
    let program =
        match named.filter(brought).or_else(|| before.program_after(&name)) {
            Some(program) => program,
            // An .msi is never the program itself: when nothing appeared, it did not install.
            None if kind == Installer::Msi => return Err(Error::Unsupported(
                "Windows' installer finished, but no program appeared. The log of what it said is in the app's folder."
                    .to_string(),
            )),
            // Nothing was installed: the file is the program itself. It is kept in its
            // folder, since the downloads folder is the person's to tidy.
            None => {
                let kept = folder.join(&name);
                std::fs::copy(installer, &kept)?;
                kept
            }
        };
    let launcher = write_launcher_with(folder, &runner, &program, &arguments)?;
    // A file that was taken for the program itself, kept beside its Windows at an
    // earlier install: nothing starts it any more.
    if let Some(was) = was.filter(|was| *was != program && was.parent() == Some(folder)) {
        if was.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("exe")) {
            let _ = std::fs::remove_file(was);
        }
    }
    Ok(launcher)
}

/// What is written beside a program for its launcher to read at each start (see
/// [`set_game`] and [`write_recipe`]), read back as names and values: the game's
/// number first, its recipe after, so that the recipe has the last word there too.
pub(crate) fn kept_beside(folder: &Path) -> Vec<(String, String)> {
    [game_file(folder), recipe_file(folder)]
        .iter()
        .filter_map(|file| std::fs::read_to_string(file).ok())
        .flat_map(|text| {
            text.lines()
                .filter_map(|line| {
                    // "unset STORE": what was said of it before no longer holds.
                    if let Some(name) = line.strip_prefix("unset ") {
                        return Some((name.trim().to_string(), None));
                    }
                    let (name, value) = line.strip_prefix("export ")?.split_once("='")?;
                    Some((name.to_string(), Some(value.strip_suffix('\'')?.replace("'\\''", "'"))))
                })
                .collect::<Vec<_>>()
        })
        .fold(Vec::new(), |mut said: Vec<(String, String)>, (name, value)| {
            said.retain(|(earlier, _)| *earlier != name);
            said.extend(value.map(|value| (name, value)));
            said
        })
}

/// Has a Windows program been set up in this folder: its own Windows, and what starts it?
pub fn is_set_up(folder: &Path) -> bool {
    folder.join("prefix").is_dir() && folder.join(RUN).is_file()
}

/// Run one more installer in the Windows of a program that is already set up: extra
/// content for a game, which its installer puts beside the game it finds there. The
/// game's launcher and choices are left as they are, and nothing new is started by it.
///
/// It is over when the installer ends. One that leaves a window of Windows' own
/// behind it would be waited for forever: it is also over once `seen` says its work
/// is there to be seen and nothing more has been written for a while. (Not sooner:
/// an installer writes into Windows' own folders long before it gets to the game.)
///
/// \[Run for real on Arch on 2026-12-05 with a real GOG account: a 6 MB add-on for a
/// game set up through Proton. Its installer found the game by itself and wrote
/// its files into the game's folder (three `goggame-<number>` files and an
/// uninstaller of its own); it ended by itself, with nothing left running. One
/// that asks a question, or does not find its game, has not been met.\]
pub fn add_to(
    dirs: &Dirs,
    folder: &Path,
    installer: &Path,
    seen: &dyn Fn(&Path) -> bool,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    let not_here = || crate::said::needs_game(None);
    if !is_set_up(folder) {
        return Err(not_here());
    }
    let runner = find_runner(dirs).ok_or_else(not_here)?;
    crate::install::stage::on(Stage::GettingReady);
    let prefix = folder.join("prefix");
    let mut last_look = std::time::Instant::now();
    let mut still: Option<(u64, std::time::Instant)> = None;
    let mut finished = || {
        if last_look.elapsed() < SETTLE_LOOK {
            return false;
        }
        last_look = std::time::Instant::now();
        if !seen(&prefix) {
            still = None;
            return false;
        }
        let size = written(&prefix.join("drive_c"), true, 0);
        match still {
            Some((same, since)) if same == size => since.elapsed() >= SETTLED_AFTER,
            _ => {
                still = Some((size, std::time::Instant::now()));
                false
            }
        }
    };
    // Told what the game itself is told each time it starts: which game it is, and
    // what its run recipe sets.
    let recipe_says = kept_beside(folder);
    let kind = installer_kind(installer);
    let (program, told) = kind.command(installer, kind.quiet());
    let told: Vec<&str> = told.iter().map(String::as_str).collect();
    run_with(&runner, &prefix, &program, &told, &recipe_says, progress, &mut finished)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The licences of every piece a test's recipe names, as the person would have
    /// accepted them on the app's page.
    fn every_piece_accepted() -> Vec<String> {
        ["d3dcompiler_43", "corefonts", "vcrun2022", "webview2", "riched20", "msls31", "arial"]
            .iter()
            .map(|piece| crumpet_fetch::agreements::of_winetricks(piece).key)
            .collect()
    }

    fn dirs(tag: &str) -> Dirs {
        let root = std::env::temp_dir().join(format!("bilby-winrun-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Dirs {
            downloads: root.join("dl"),
            applications: root.join("apps"),
            menu: root.join("menu"),
            flatpak: root.join("flatpak-program"),
            elevate: root.join("elevate-program"),
            terminal: None,
            flatpak_roots: vec![],
            programs: Vec::new(),
            cache: root.join("cache"),
            config: root.join("config"),
            desktop: None,
        }
    }

    /// The EA app's own folders (seen on Arch, 2026-12-24).
    #[test]
    fn a_piece_that_cannot_be_had_does_not_keep_the_others_out() {
        let prefix = dirs("pieces").cache.join("prefix");
        std::fs::create_dir_all(&prefix).unwrap();
        let written = prefix.join("winetricks.log");
        let pieces: Vec<String> = ["old", "font", "webview2"].map(String::from).to_vec();
        // As umu does it: it stops at one that is in there already, and winetricks writes
        // down each that went in, before it stops at one that it cannot have.
        let mut ran = Vec::new();
        let mut put_in = |lost: &[&str]| {
            ran.clear();
            let done = put_in_pieces(&pieces, &prefix, &mut |some| {
                ran.push(some.join(" "));
                let before = std::fs::read_to_string(&written).unwrap_or_default();
                if some.iter().any(|piece| before.lines().any(|line| line == *piece)) {
                    return Err(Error::Unsupported("already in there".to_string()));
                }
                for piece in some {
                    if lost.contains(piece) {
                        return Err(Error::Unsupported(format!("{piece} is gone")));
                    }
                    let before = std::fs::read_to_string(&written).unwrap_or_default();
                    std::fs::write(&written, format!("{before}{piece}\n")).unwrap();
                }
                Ok(())
            });
            (done.map_err(|e| e.to_string()), ran.clone())
        };
        // None can be had: it is not installed without any, whatever they are.
        let (said, _) = put_in(&["old", "font", "webview2"]);
        assert!(said.unwrap_err().contains("is gone"));
        let without: Vec<String> = pieces[..2].to_vec();
        let lost = put_in_pieces(&without, &prefix, &mut |_| Err(Error::Unsupported("gone".to_string())));
        assert!(lost.is_err());
        // One cannot: the others go in one by one. Without WebView2 it is not gone on with.
        let (said, ran) = put_in(&["old", "webview2"]);
        assert!(said.unwrap_err().contains("webview2 is gone"));
        assert_eq!(ran, ["old font webview2", "old", "font", "webview2"]);
        // Tried again, what is in there is not asked for again.
        assert_eq!(put_in(&["old"]), (Ok(()), ["old webview2", "old", "webview2"].map(String::from).to_vec()));
        // Nor does the one that cannot be had stop an update, on its own. WebView2 does.
        assert_eq!(put_in(&["old"]), (Ok(()), vec!["old".to_string()]));
        std::fs::write(&written, "old\nfont\n").unwrap();
        let (said, ran) = put_in(&["webview2"]);
        assert!(said.is_err() && ran == ["webview2"], "{said:?}");
        // All of them at once where all can be had, and nothing where all are in.
        std::fs::remove_file(&written).unwrap();
        assert_eq!(put_in(&[]), (Ok(()), vec!["old font webview2".to_string()]));
        assert_eq!(put_in(&[]), (Ok(()), vec![]));
        // One that was lost after others went in is all that is left out.
        std::fs::remove_file(&written).unwrap();
        assert_eq!(put_in(&["font"]).1, ["old font webview2", "font", "webview2"]);
        // Stopped by the person, nothing more is put in.
        std::fs::remove_file(&written).unwrap();
        let mut asked = 0;
        let stopped = put_in_pieces(&pieces, &prefix, &mut |some| {
            asked += 1;
            Err(match some.len() {
                1 => Error::Cancelled,
                _ => Error::Unsupported("old is gone".to_string()),
            })
        });
        assert!(matches!(stopped, Err(Error::Cancelled)) && asked == 2);
    }

    #[test]
    fn a_program_kept_below_its_version_is_found() {
        let dirs = dirs("by-version");
        let prefix = dirs.applications.join("prefix");
        let app = prefix.join("drive_c/Program Files/Electronic Arts/EA Desktop");
        for (path, size) in [
            ("VC/vc_redist-14.34.31938.x64.exe", 900),
            ("13.847.2.6362/EA Desktop/EABackgroundService.exe", 200),
            ("13.847.2.6362/EA Desktop/EADesktop.exe", 300),
        ] {
            std::fs::create_dir_all(app.join(path).parent().unwrap()).unwrap();
            std::fs::write(app.join(path), vec![0u8; size]).unwrap();
        }
        let found =
            installed_program(&HashSet::new(), &programs_in(&prefix), "EAappInstaller-13.847.2.6362-17256488.exe");
        assert_eq!(found, Some(app.join("13.847.2.6362/EA Desktop/EADesktop.exe")));
        let _ = std::fs::remove_dir_all(dirs.applications.parent().unwrap());
    }

    /// As Battle.net did for real (2026-12-24): its installer opens it, and its log and
    /// the caches of its pages grow for as long as it is open.
    #[test]
    fn what_a_running_program_logs_and_caches_does_not_keep_an_installing_going() {
        let dirs = dirs("settled");
        // (What is above it says nothing: the tests' own folder on Windows is in an AppData.)
        let drive = dirs.applications.join("AppData/drive_c");
        let write = |path: &str, text: &str| {
            let path = drive.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("Program Files/Tern/Tern.exe", "a program");
        let installed = written(&drive, false, 0);
        write("ProgramData/Tern/Agent/Logs/Agent-1.txt", &"one more line".repeat(100_000));
        write("ProgramData/Tern/setup.log", "another");
        write("users/me/AppData/Local/Tern/BrowserCaches/Network/State", "{}");
        write("users/me/AppData/Local/Tern/Local State", "{}");
        write("Program Files/chrome_BITS_12_34/part.crx3", "a part");
        assert_eq!(written(&drive, false, 0), installed);
        write("Program Files/Tern/more.dll", "a piece of it");
        let more = written(&drive, false, 0);
        assert_ne!(more, installed);
        write("users/me/AppData/Local/Temp/page.tmp", "a page's");
        assert_eq!(written(&drive, false, 0), more);
        write("users/me/AppData/Local/Temp/next.msi", &"still to be put in".repeat(100_000));
        assert_ne!(written(&drive, false, 0), more);
        // An installer's own store of parts is no program's cache.
        let more = written(&drive, false, 0);
        write("ProgramData/Package Cache/{1}/state.rsm", "small");
        assert_eq!(written(&drive, false, 0), more);
        write("ProgramData/Package Cache/{1}/next.msi", &"still to be put in".repeat(100_000));
        assert_ne!(written(&drive, false, 0), more);
        // One that installs into the person's own folder is seen there.
        let theirs = written(&drive, true, 0);
        write("users/me/AppData/Local/Programs/Tern/Tern.exe", "a program");
        assert_ne!(written(&drive, true, 0), theirs);
        let _ = std::fs::remove_dir_all(dirs.applications.parent().unwrap());
    }

    #[test]
    fn what_is_kept_beside_a_program_is_read_back_as_its_launcher_reads_it() {
        let dirs = dirs("kept");
        let folder = root(&dirs).join("a-game");
        std::fs::create_dir_all(&folder).unwrap();
        assert!(kept_beside(&folder).is_empty());
        set_game(&folder, Some(("umu-123", "gog"))).unwrap();
        let said = |name: &str, value: &str| (name.to_string(), value.to_string());
        assert_eq!(kept_beside(&folder), [said("GAMEID", "umu-123"), said("STORE", "gog")]);
        // Its recipe has the last word, and one that names a game and no store takes
        // the store away: another game's number must not go with this one's store.
        std::fs::write(
            recipe_file(&folder),
            "# a note\nunset STORE\nexport GAMEID='umu-9'\nexport SAID='it'\\''s here'\nnot a line of ours\n",
        )
        .unwrap();
        assert_eq!(kept_beside(&folder), [said("GAMEID", "umu-9"), said("SAID", "it's here")]);
        // With no game set up there, nothing is run and nothing is fetched.
        assert!(!is_set_up(&folder));
        let refused = add_to(&dirs, &folder, Path::new("setup.exe"), &|_| true, &mut |_, _| true).unwrap_err();
        assert!(refused.to_string().contains("needs its game"), "{refused}");
    }

    #[test]
    fn a_program_has_one_folder_whatever_its_version() {
        let dirs = dirs("folders");
        let one = folder_for(
            &dirs,
            "https://github.com/notepad-plus-plus/notepad-plus-plus/releases/download/v8.9/npp.8.9.Installer.x64.exe",
        );
        let next = folder_for(
            &dirs,
            "https://github.com/notepad-plus-plus/notepad-plus-plus/releases/download/v9.0/npp.9.0.Installer.x64.exe",
        );
        assert_eq!(one, next);
        assert_eq!(one, root(&dirs).join("github.com-notepad-plus-plus-notepad-plus-plus"));
        // Two files that end in the same word are two programs.
        let shared = |project: &str| {
            folder_for(&dirs, &format!("https://sourceforge.net/projects/{project}/files/Setup.exe/download"))
        };
        assert_ne!(shared("lamp"), shared("kettle"));
        // Known by its app, a program's folder is that app's, however its id is written.
        assert_eq!(folder_for_app(&dirs, "github:A/b", None), folder_for_app(&dirs, "github:a/B", None));
        assert_ne!(folder_for_app(&dirs, "github:a/b-c", None), folder_for_app(&dirs, "github:a-b/c", None));
        assert_eq!(folder_for_app(&dirs, "github:../../etc", None).parent().unwrap(), root(&dirs));
        // Nothing in an address can lead out of the folder.
        let odd = folder_for(&dirs, "https://example.org/../../etc/Some App (1).exe?x=../y");
        assert_eq!(odd.parent().unwrap(), root(&dirs));
        assert!(!odd.file_name().unwrap().to_string_lossy().contains(".."), "{odd:?}");
        assert_eq!(folder_of(&dirs, &one.join("run")), Some(one.clone()));
        assert_eq!(folder_of(&dirs, &one.join("prefix").join("run")), None);
        assert_eq!(folder_of(&dirs, &root(&dirs).join(".runner").join("run")), None);
        assert_eq!(folder_of(&dirs, &dirs.applications.join("run")), None);
    }

    #[test]
    #[cfg(unix)]
    fn a_program_runs_as_the_general_choices_say_unless_it_says_otherwise() {
        use std::os::unix::fs::PermissionsExt;
        let dirs = dirs("choices");
        let folder = root(&dirs).join("thing");
        std::fs::create_dir_all(&folder).unwrap();
        // A stand-in for the launcher that writes down how it was run.
        let fake = root(&dirs).join("umu-run");
        std::fs::write(
            &fake,
            "#!/bin/sh\necho \"proton=${PROTONPATH:-standard} hud=${MANGOHUD:-0} $@\" > \"$WINEPREFIX/../ran\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::create_dir_all(folder.join("prefix")).unwrap();
        let launcher = write_launcher(&folder, &fake, &folder.join("prefix").join("thing.exe")).unwrap();
        let ran = || {
            // Whatever the person's own shell has set is not what decides.
            let status = std::process::Command::new(&launcher).env("PROTONPATH", "something-else").status().unwrap();
            assert!(status.success());
            std::fs::read_to_string(folder.join("ran")).unwrap()
        };
        let (general, own) = (general_choices(&dirs), app_choices(&folder));

        // Nothing chosen: no file is left, and it runs as it always did.
        Choices::default().write(&general).unwrap();
        assert!(!general.exists());
        assert!(ran().starts_with("proton=something-else hud=0"), "nothing said, nothing changed");
        // In general: GE-Proton, with the figures shown.
        let wanted = Choices { proton: Proton::Ge, overlay: Some(true), gamemode: None };
        wanted.write(&general).unwrap();
        assert_eq!(Choices::read(&general), wanted);
        assert!(ran().starts_with("proton=GE-Proton hud=1"));
        // This program alone: the standard Proton and no figures.
        let mine = Choices { proton: Proton::Standard, overlay: Some(false), gamemode: Some(true) };
        mine.write(&own).unwrap();
        assert_eq!(Choices::read(&own), mine);
        assert!(ran().starts_with("proton=standard hud=0"));
        assert_eq!(Choices::default().over(wanted), wanted);
        assert_eq!(mine.over(wanted), mine);
        assert_eq!(proton_for(&folder), None);
        std::fs::remove_file(&own).unwrap();
        assert_eq!(proton_for(&folder), Some("GE-Proton"));
        // A line that is not the store's changes nothing when read back.
        std::fs::write(&own, "rm -rf /\nexport PROTONPATH=/somewhere\nexport MANGOHUD=1\n").unwrap();
        assert_eq!(Choices::read(&own), Choices { overlay: Some(true), ..Choices::default() });
        assert!(open_tool(&dirs, &folder, "regedit; rm -rf /").is_err());
    }

    #[test]
    fn installers_that_can_be_quiet_are_known_by_their_marks() {
        let dirs = dirs("kinds");
        std::fs::create_dir_all(&dirs.cache).unwrap();
        let file = |name: &str, body: &[u8]| {
            let path = dirs.cache.join(name);
            std::fs::write(&path, body).unwrap();
            path
        };
        assert_eq!(installer_kind(&file("a.exe", b"MZ....Nullsoft.NSIS.exehead....")), Installer::Nullsoft);
        assert_eq!(installer_kind(&file("b.exe", b"MZ....Inno Setup Setup Data (6.2.0)....")), Installer::Inno);
        assert_eq!(installer_kind(&file("c.exe", b"MZ....just a program....")), Installer::Unknown);
        assert_eq!(installer_kind(&dirs.cache.join("missing.exe")), Installer::Unknown);
        let mut msi = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        msi.extend_from_slice(b"....Windows Installer....");
        assert_eq!(installer_kind(&file("setup.bin", &msi)), Installer::Msi, "by what it is");
        assert_eq!(installer_kind(&file("1PasswordSetup.msi", b"....")), Installer::Msi, "by its name");
        assert_eq!(
            installer_kind(&file("fake.msi", b"MZ....Nullsoft.NSIS....")),
            Installer::Nullsoft,
            "a program named so"
        );
        let (program, told) =
            Installer::Msi.command(Path::new("/home/a/dl/1Password Setup.msi"), Installer::Msi.quiet());
        assert_eq!(program, Path::new("msiexec"));
        assert_eq!(told, ["/i", "Z:\\home\\a\\dl\\1Password Setup.msi", "/qn", "/norestart"]);
        assert_eq!(
            Installer::Inno.command(Path::new("/a/b.exe"), &["/SP-"]),
            (PathBuf::from("/a/b.exe"), vec!["/SP-".to_string()])
        );
        assert_eq!(Installer::Nullsoft.quiet(), ["/S"]);
        assert!(Installer::Inno.quiet().contains(&"/VERYSILENT") && Installer::Unknown.quiet().is_empty());
    }

    #[test]
    fn the_app_is_told_from_its_helpers() {
        let dirs = dirs("programs");
        let prefix = dirs.cache.join("prefix");
        let put = |path: &str, size: usize| {
            let full = prefix.join("drive_c").join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(&full, vec![0u8; size]).unwrap();
            full
        };
        put("Program Files/Internet Explorer/iexplore.exe", 10);
        put("windows/notepad.exe", 10);
        let before = programs_in(&prefix);
        assert!(before.is_empty(), "what Windows starts with is nobody's app: {before:?}");
        let app = put("Program Files/7-Zip/7zFM.exe", 900);
        put("Program Files/7-Zip/7z.exe", 500);
        put("Program Files/7-Zip/7zG.exe", 600);
        put("Program Files/7-Zip/Uninstall.exe", 5000);
        put("Program Files/7-Zip/Lang/extra/deep/tool.exe", 9000);
        let now = programs_in(&prefix);
        assert_eq!(installed_program(&before, &now, "7z2409-x64.exe"), Some(app));
        // One that installs for one person, under a name unlike its installer's: the largest.
        let own = put("users/steamuser/AppData/Local/Programs/Thing/Thing.exe", 700);
        put("users/steamuser/AppData/Local/Programs/Thing/crashpad_handler.exe", 9000);
        let later = programs_in(&prefix);
        assert_eq!(installed_program(&now, &later, "setup-v2.exe"), Some(own));
        assert_eq!(installed_program(&later, &later, "setup.exe"), None);
    }

    #[test]
    fn what_a_launcher_starts_is_read_back_from_it() {
        let dirs = dirs("started-by");
        let folder = root(&dirs).join("it's a thing");
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(started_by(&folder), None);
        let program = folder.join("prefix").join("Bob's 'App'").join("App.exe");
        write_launcher_with(&folder, Path::new("/opt/it's/umu-run"), &program, &["-a 'b'".to_string()]).unwrap();
        assert_eq!(started_by(&folder), Some(program));
        std::fs::write(folder.join(RUN), "exec 'cut off").unwrap();
        assert_eq!(started_by(&folder), None);
    }

    /// Which program is started after a newer version was put over an older one.
    #[test]
    #[cfg(unix)]
    fn a_newer_version_is_what_is_started_after_an_update() {
        let dirs = dirs("after");
        let place = |name: &str| root(&dirs).join(name).join("prefix/drive_c/Program Files");
        let put = |file: PathBuf, size: usize| {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            // (Later than what was there by more than the clock of file times ticks.)
            std::thread::sleep(std::time::Duration::from_millis(30));
            std::fs::write(&file, vec![0u8; size]).unwrap();
            file
        };
        let before = |name: &str, program: &Path| {
            let folder = root(&dirs).join(name);
            write_launcher(&folder, Path::new("/umu-run"), program).unwrap();
            Before::of(&folder)
        };
        // Written again, with a new helper beside it: still the program.
        let app = put(place("same").join("App/App.exe"), 10);
        let was = before("same", &app);
        assert_eq!(was.written("App-2.exe"), None, "nothing is done yet");
        put(app.clone(), 10);
        put(place("same").join("App/AppTool.exe"), 900);
        assert_eq!(was.written("App-2.exe").is_some(), was.program_after("App-2.exe").is_some());
        assert_eq!(was.program_after("App-2.exe"), Some(app.clone()));
        // Each version in a folder of its own, the older one left: the newer.
        let old = put(place("folders").join("App/1.0/App.exe"), 900);
        let was = before("folders", &old);
        let new = put(place("folders").join("App/2.0/App.exe"), 10);
        assert_eq!(was.program_after("App-2.exe"), Some(new));
        // The same, with one at the top that starts whichever is newest: that one.
        let top = put(place("top").join("App/App.exe"), 10);
        let was = before("top", &top);
        put(place("top").join("App/2.0/App.exe"), 900);
        assert_eq!(was.program_after("App-2.exe"), Some(top));
        // Nothing to change: as it was.
        assert_eq!(before("same", &app).program_after("App-2.exe"), Some(app));
        // Two programs an earlier version put in one folder: the one being installed.
        let other = put(place("two").join("Other/Other.exe"), 10);
        let mine = put(place("two").join("Lamp/Lamp.exe"), 10);
        let was = before("two", &other);
        put(mine.clone(), 20);
        assert_eq!(was.program_after("Lamp-2-Setup.exe"), Some(mine));
        // A program that is one file, kept beside its Windows: what else lies in there is
        // not taken for it, and the new file is.
        let tool = root(&dirs).join("alone").join("Tool-1.0.exe");
        put(place("alone").join("Runtime/bin/node.exe"), 900);
        std::fs::write(&tool, "tool").unwrap();
        assert_eq!(before("alone", &tool).program_after("Tool-1.1.exe"), None);
        // But an install that was cut short, with nothing started from there yet.
        let lamp = put(place("cut").join("Lamp/Lamp.exe"), 10);
        assert_eq!(Before::of(&root(&dirs).join("cut")).program_after("Setup.exe"), Some(lamp));
    }

    #[test]
    #[cfg(unix)]
    fn an_installer_is_run_in_its_own_folder_and_given_a_launcher() {
        use std::os::unix::fs::PermissionsExt;
        let mut dirs = dirs("install");
        // A stand-in for the launcher, on the PATH: it "installs" by making the app,
        // and writes down what it was told.
        let bin = dirs.cache.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake = bin.join("umu-run");
        std::fs::write(
            &fake,
            "#!/bin/sh\necho \"$GAMEID $@\" >> \"$WINEPREFIX/../told\"\nmkdir -p \"$WINEPREFIX/drive_c/Program Files/7-Zip\"\nprintf app > \"$WINEPREFIX/drive_c/Program Files/7-Zip/7zFM.exe\"\nprintf u > \"$WINEPREFIX/drive_c/Program Files/7-Zip/Uninstall.exe\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        dirs.programs = vec![bin];
        std::fs::create_dir_all(&dirs.downloads).unwrap();
        let installer = dirs.downloads.join("7z2409-x64.exe");
        std::fs::write(&installer, b"MZ..Nullsoft.NSIS.exehead..").unwrap();

        struct NoNet;
        impl Http for NoNet {
            // Only the list of run recipes is asked for, and there is none to be had.
            fn get(&self, url: &str) -> Result<String> {
                // (The newer list, then the one older releases read; each at its new home
                // first, then where it was: see `moved`.)
                assert!(
                    url == crumpet_fetch::runrecipe::SHARED
                        || url == crumpet_fetch::runrecipe::SHARED_BEFORE
                        || crumpet_fetch::moved::new_home(crumpet_fetch::runrecipe::SHARED).as_deref() == Some(url),
                    "{url}"
                );
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                unreachable!("the launcher is here already: nothing is fetched")
            }
        }
        let url = "https://www.7-zip.org/a/7z2409-x64.exe";
        let launcher = install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap();
        let folder = folder_for(&dirs, url);
        assert_eq!(launcher, folder.join("run"));
        assert_eq!(folder_of(&dirs, &launcher), Some(folder.clone()));
        // The installer was told to ask nothing, in the app's own Windows.
        let told = std::fs::read_to_string(folder.join("told")).unwrap();
        assert_eq!(told.trim(), format!("umu-default {} /S", installer.display()));
        // What starts it runs the app, not its uninstaller, in the same Windows.
        let script = std::fs::read_to_string(&launcher).unwrap();
        assert!(script.contains(&format!("export WINEPREFIX='{}'", folder.join("prefix").display())), "{script}");
        assert!(script.contains("7-Zip/7zFM.exe' \"$@\"") && !script.contains("Uninstall"), "{script}");
        assert!(std::fs::metadata(&launcher).unwrap().permissions().mode() & 0o111 != 0);
        // Started, it runs the launcher on the app.
        // (A test beside this one can hold the file open for an instant, only just written.)
        let started = crate::install::not_while_busy(|| std::process::Command::new(&launcher).arg("--flag").status());
        assert!(started.unwrap().success());
        let told = std::fs::read_to_string(folder.join("told")).unwrap();
        assert!(told.lines().last().unwrap().ends_with("7-Zip/7zFM.exe --flag"), "{told}");

        // Without the launcher and without Python, it says so before fetching anything.
        dirs.programs = Vec::new();
        let none = install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap_err();
        assert!(none.to_string().contains("Python 3"), "{none}");
    }

    #[test]
    fn the_launcher_is_only_taken_if_it_is_the_file_that_was_pinned() {
        use sha2::{Digest, Sha256};
        // A parcel like the real one: the launcher, and something that is not wanted.
        let mut parcel = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut parcel);
            for (name, body) in [("umu/umu-run", &b"#!/usr/bin/env python3\n"[..]), ("umu/../../evil", &b"x"[..])] {
                let mut header = tar::Header::new_gnu();
                header.set_size(body.len() as u64);
                header.set_mode(0o755);
                header.set_entry_type(tar::EntryType::Regular);
                // Set the name as bytes: a parcel may name anything.
                header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
                header.set_cksum();
                builder.append(&header, body).unwrap();
            }
            builder.finish().unwrap();
        }
        struct Serves(Vec<u8>);
        impl Http for Serves {
            fn get(&self, _: &str) -> Result<String> {
                unreachable!()
            }
            fn download(&self, _: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                std::fs::write(dest, &self.0)?;
                Ok(crumpet_fetch::http::hex(&Sha256::digest(&self.0)))
            }
        }
        let sum = crumpet_fetch::http::hex(&Sha256::digest(&parcel));
        let dirs = dirs("fetch");
        let http = Serves(parcel);
        let wrong =
            fetch_runner_from(&http, &dirs, "https://example.invalid/umu.tar", &"0".repeat(64), &mut |_, _| true);
        assert!(matches!(wrong, Err(Error::DigestMismatch { .. })));
        assert!(find_runner(&dirs).is_none(), "a file that is not the pinned one is not kept");
        let runner =
            fetch_runner_from(&http, &dirs, "https://example.invalid/umu.tar", &sum, &mut |_, _| true).unwrap();
        assert_eq!(find_runner(&dirs), Some(runner.clone()));
        assert_eq!(std::fs::read(&runner).unwrap(), b"#!/usr/bin/env python3\n");
        // Only the launcher was written: nothing else from the parcel, nowhere else.
        let written: Vec<_> =
            std::fs::read_dir(runner.parent().unwrap()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(written, ["umu-run"]);
        assert!(!dirs.applications.join("evil").exists() && !root(&dirs).join("evil").exists());
    }

    /// A game the umu database knows is started as that game; a run recipe that
    /// names the game has the last word; and only a number that is one is written.
    #[test]
    #[cfg(unix)]
    fn a_known_game_is_started_as_that_game() {
        use std::os::unix::fs::PermissionsExt;
        let dirs = dirs("known-game");
        let folder = root(&dirs).join("a-game");
        std::fs::create_dir_all(folder.join("prefix")).unwrap();
        let fake = folder.join("fake-umu-run");
        std::fs::write(&fake, "#!/bin/sh\necho \"id=$GAMEID store=$STORE\" > \"$WINEPREFIX/../told\"\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let run = write_launcher(&folder, &fake, &folder.join("game.exe")).unwrap();
        let told = || {
            assert!(std::process::Command::new(&run).status().unwrap().success());
            std::fs::read_to_string(folder.join("told")).unwrap().trim().to_string()
        };
        assert_eq!(told(), "id=umu-default store=");
        set_game(&folder, Some(("umu-61500", "gog"))).unwrap();
        assert_eq!(told(), "id=umu-61500 store=gog");
        // What its run recipe says of which game it is comes after, and stands.
        std::fs::write(recipe_file(&folder), "export GAMEID='umu-other'\nexport STORE='none'\n").unwrap();
        assert_eq!(told(), "id=umu-other store=none");
        // A recipe that names the game and no store: no store, not the one before.
        let recipe: crumpet_fetch::runrecipe::RunRecipe =
            serde_json::from_str(r#"{"id":"a-game","name":"A Game","umu":{"id":"umu-another"}}"#).unwrap();
        write_recipe(&folder, &recipe).unwrap();
        assert_eq!(told(), "id=umu-another store=");
        std::fs::remove_file(recipe_file(&folder)).unwrap();
        // Not a number of the database's: refused, and what was there stays.
        for (id, store) in [("61500", "gog"), ("umu-x'; touch /tmp/x; '", "gog"), ("umu-61500", "GOG; x")] {
            assert!(set_game(&folder, Some((id, store))).is_err(), "{id} {store}");
        }
        assert_eq!(told(), "id=umu-61500 store=gog");
        // No longer known: as any program.
        set_game(&folder, None).unwrap();
        set_game(&folder, None).unwrap();
        assert_eq!(told(), "id=umu-default store=");
    }

    #[test]
    #[cfg(unix)]
    fn a_program_with_a_run_recipe_is_set_up_as_its_recipe_says() {
        use std::os::unix::fs::PermissionsExt;
        let mut dirs = dirs("run-recipe");
        // A stand-in for the launcher: it writes down each thing it is asked and what
        // it was told with it, and "installs" where the real installer would.
        let bin = dirs.cache.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake = bin.join("umu-run");
        std::fs::write(
            &fake,
            "#!/bin/sh\necho \"id=$GAMEID store=$STORE proton=${PROTONPATH:-standard} dlls=$WINEDLLOVERRIDES nvapi=$PROTON_ENABLE_NVAPI :: $@\" >> \"$WINEPREFIX/../told\"\ncase \"$1\" in winetricks) exit 0;; esac\nmkdir -p \"$WINEPREFIX/drive_c/Program Files (x86)/Ubisoft/Ubisoft Game Launcher\"\nprintf app > \"$WINEPREFIX/drive_c/Program Files (x86)/Ubisoft/Ubisoft Game Launcher/UbisoftConnect.exe\"\nprintf big-helper-program > \"$WINEPREFIX/drive_c/Program Files (x86)/Ubisoft/Ubisoft Game Launcher/upc.exe\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        dirs.programs = vec![bin];
        std::fs::create_dir_all(&dirs.downloads).unwrap();
        let installer = dirs.downloads.join("UbisoftConnectInstaller.exe");
        std::fs::write(&installer, b"MZ..some installer of no known kind..").unwrap();
        // The person's own recipe for it, with everything a recipe can say.
        let own = dirs.config.join("run-recipes");
        std::fs::create_dir_all(&own).unwrap();
        let recipe = r#"{
          "format": 1, "id": "ubisoft-connect", "name": "Ubisoft Connect",
          "installers": ["UbisoftConnectInstaller.exe"],
          "proton": "ge",
          "umu": { "id": "umu-ubisoftconnect", "store": "ubisoft" },
          "winetricks": ["d3dcompiler_43", "corefonts"],
          "overrides": { "nvapi,nvapi64": "disabled" },
          "environment": { "PROTON_ENABLE_NVAPI": "0" },
          "installer_arguments": ["/S"],
          "program": "drive_c/Program Files (x86)/Ubisoft/Ubisoft Game Launcher/UbisoftConnect.exe",
          "arguments": ["-quiet's"],
          "files": [ { "path": "drive_c/users/{user}/AppData/Local/Ubisoft Game Launcher/settings.yaml", "content": "overlay:\n  enabled: false\n" } ]
        }"#;
        std::fs::write(own.join("ubisoft-connect.json"), recipe).unwrap();

        struct NoNet;
        impl Http for NoNet {
            // The shared list is asked for (others may fit too) and is not to be had.
            fn get(&self, url: &str) -> Result<String> {
                // (The newer list, then the one older releases read; each at its new home
                // first, then where it was: see `moved`.)
                assert!(
                    url == crumpet_fetch::runrecipe::SHARED
                        || url == crumpet_fetch::runrecipe::SHARED_BEFORE
                        || crumpet_fetch::moved::new_home(crumpet_fetch::runrecipe::SHARED).as_deref() == Some(url),
                    "{url}"
                );
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                unreachable!("the launcher is here already: nothing is fetched")
            }
        }
        let url = "https://ubistatic3-a.akamaihd.net/orbit/launcher_installer/UbisoftConnectInstaller.exe";
        // Their licences not accepted: nothing is put in, and it says which.
        let owed = install(&NoNet, &dirs, url, &installer, &[], &mut |_, _| true).unwrap_err().told("");
        assert_eq!(owed.summary, "Open its page to install it: its licences are shown there first.");
        assert!(owed.detail.contains("DirectX") && owed.detail.contains("core fonts"), "{owed:?}");
        assert!(!folder_for(&dirs, url).join("told").exists(), "nothing was run");
        let launcher = install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap();
        let folder = folder_for(&dirs, url);
        let prefix = folder.join("prefix");
        // Its settings file was there before anything ran.
        let settings = prefix.join("drive_c/users/steamuser/AppData/Local/Ubisoft Game Launcher/settings.yaml");
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), "overlay:\n  enabled: false\n");
        // First the pieces it needs, then its installer, each told what the recipe sets.
        let told = std::fs::read_to_string(folder.join("told")).unwrap();
        let lines: Vec<&str> = told.lines().collect();
        let says = "id=umu-ubisoftconnect store=ubisoft proton=GE-Proton dlls=nvapi,nvapi64=d nvapi=0 ::";
        assert_eq!(lines[0], format!("{says} winetricks d3dcompiler_43 corefonts"));
        assert_eq!(lines[1], format!("{says} {} /S", installer.display()));
        // What starts it is the program the recipe names (not the larger file beside
        // it), reads what the recipe sets before the person's own choices, and
        // passes on what the recipe says to tell it, safely quoted.
        let script = std::fs::read_to_string(&launcher).unwrap();
        assert!(script.contains("Ubisoft Game Launcher/UbisoftConnect.exe' '-quiet'\\''s' \"$@\""), "{script}");
        let at = |what: &str| script.find(what).unwrap_or_else(|| panic!("{what} in {script}"));
        assert!(at("/recipe' ] && .") < at("/.settings' ] && ."), "the person's choices are read after the recipe's");
        assert_eq!(recipe_of(&folder).as_deref(), Some("ubisoft-connect"));
        let kept = std::fs::read_to_string(recipe_file(&folder)).unwrap();
        assert!(kept.contains("export GAMEID='umu-ubisoftconnect'") && kept.contains("export PROTONPATH='GE-Proton'"));
        assert!(kept.contains("export WINEDLLOVERRIDES='nvapi,nvapi64=d'") && kept.contains("export STORE='ubisoft'"));
        // Started, it is run as that game, and the person's own choice of Proton wins.
        std::fs::remove_file(folder.join("told")).unwrap();
        assert!(std::process::Command::new(&launcher).status().unwrap().success());
        let ran = std::fs::read_to_string(folder.join("told")).unwrap();
        assert!(ran.starts_with("id=umu-ubisoftconnect store=ubisoft proton=GE-Proton"), "{ran}");
        Choices { proton: Proton::Standard, ..Choices::default() }.write(&app_choices(&folder)).unwrap();
        std::fs::remove_file(folder.join("told")).unwrap();
        assert!(std::process::Command::new(&launcher).status().unwrap().success());
        assert!(std::fs::read_to_string(folder.join("told")).unwrap().contains("proton=standard"));
        // Choosing no recipe on its page: installed again, nothing of the recipe is
        // followed, and it runs as any program does.
        crumpet_fetch::runrecipe::choose(&dirs.config, &key_of(&folder), Some("")).unwrap();
        std::fs::remove_file(folder.join("told")).unwrap();
        std::fs::write(&installer, b"MZ..some installer of no known kind..").unwrap();
        install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap();
        assert_eq!(recipe_of(&folder), None);
        let plain = std::fs::read_to_string(folder.join("told")).unwrap();
        assert!(plain.starts_with("id=umu-default") && !plain.contains("winetricks"), "{plain}");
        // The standard Proton, chosen above, is also what its installer runs on where the
        // recipe asks for another: the same Windows is not set up by one and run by the other.
        crumpet_fetch::runrecipe::choose(&dirs.config, &key_of(&folder), None).unwrap();
        std::fs::remove_file(folder.join("told")).unwrap();
        install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap();
        let ran = std::fs::read_to_string(folder.join("told")).unwrap();
        assert!(ran.lines().count() == 2 && ran.lines().all(|line| line.contains("proton=standard ")), "{ran}");
        // And Windows' own settings are opened as that game too.
        std::fs::remove_file(folder.join("told")).unwrap();
        open_tool(&dirs, &folder, "winecfg").unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let opened = loop {
            let said = std::fs::read_to_string(folder.join("told")).unwrap_or_default();
            if said.contains("winecfg") || std::time::Instant::now() > until {
                break said;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(opened.starts_with("id=umu-ubisoftconnect store=ubisoft proton=standard dlls=nvapi"), "{opened}");
        // A file that their own recipe writes says what the recipe says now, though nothing was
        // pressed on its page.
        std::fs::write(own.join("ubisoft-connect.json"), recipe.replace("enabled: false", "enabled: maybe")).unwrap();
        install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap();
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), "overlay:\n  enabled: maybe\n");
        // Neither chosen nor their own, it is the launcher's own recipe that is followed. A
        // settings file that is there is the person's by now, and stays.
        std::fs::remove_file(own.join("ubisoft-connect.json")).unwrap();
        let settings = prefix.join("drive_c/users/steamuser/AppData/Local/Ubisoft Game Launcher/settings.yaml");
        std::fs::write(&settings, "mine").unwrap();
        std::fs::remove_file(folder.join("told")).unwrap();
        install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap();
        assert!(std::fs::read_to_string(folder.join("told"))
            .unwrap()
            .contains(":: winetricks d3dcompiler_43 corefonts"));
        assert_eq!(recipe_of(&folder).as_deref(), Some("ubisoft-connect"));
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), "mine");
        // An update that asks nobody about its licences (the command line's) puts nothing
        // more in, and what the program was set up with stays.
        let set = std::fs::read_to_string(recipe_file(&folder)).unwrap();
        std::fs::remove_file(folder.join("told")).unwrap();
        install(&NoNet, &dirs, url, &installer, &[], &mut |_, _| true).unwrap();
        assert!(!std::fs::read_to_string(folder.join("told")).unwrap().contains("winetricks"));
        assert_eq!(std::fs::read_to_string(recipe_file(&folder)).unwrap(), set);
        // Only what was accepted of it goes in.
        let one = crumpet_fetch::agreements::of_winetricks("corefonts").key;
        std::fs::remove_file(folder.join("told")).unwrap();
        install(&NoNet, &dirs, url, &installer, &[one], &mut |_, _| true).unwrap();
        let told = std::fs::read_to_string(folder.join("told")).unwrap();
        assert!(told.contains("winetricks corefonts") && !told.contains("d3dcompiler"), "{told}");
        // Nor is it one where the first try got no further than the recipe.
        std::fs::remove_file(folder.join(RUN)).unwrap();
        install(&NoNet, &dirs, url, &installer, &[], &mut |_, _| true).unwrap();
        assert_eq!(recipe_of(&folder), None);
        std::fs::write(recipe_file(&folder), &set).unwrap();
        // Not set up by it before, it is done without.
        std::fs::remove_file(recipe_file(&folder)).unwrap();
        std::fs::remove_file(folder.join("told")).unwrap();
        install(&NoNet, &dirs, url, &installer, &[], &mut |_, _| true).unwrap();
        assert!(!std::fs::read_to_string(folder.join("told")).unwrap().contains("winetricks"));
        assert_eq!(recipe_of(&folder), None);
        // The one they chose is gone: said, and no other is followed in its place.
        crumpet_fetch::runrecipe::choose(&dirs.config, &key_of(&folder), Some("gone")).unwrap();
        std::fs::write(folder.join("told"), "").unwrap();
        let gone = install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap_err();
        assert_eq!(gone.told("").summary, "The run recipe you chose can't be found.");
        assert_eq!(std::fs::read_to_string(folder.join("told")).unwrap(), "", "nothing was run");
        crumpet_fetch::runrecipe::choose(&dirs.config, &key_of(&folder), None).unwrap();
        // It names a program that is there and that the installer did not bring (one of
        // the pieces did): what the installer brought is started.
        let other = "drive_c/Program Files/Piece/Piece.exe";
        std::fs::create_dir_all(prefix.join(other).parent().unwrap()).unwrap();
        std::fs::write(prefix.join(other), "x").unwrap();
        let named =
            recipe.replace("drive_c/Program Files (x86)/Ubisoft/Ubisoft Game Launcher/UbisoftConnect.exe", other);
        assert_ne!(named, recipe);
        std::fs::write(own.join("ubisoft-connect.json"), named).unwrap();
        install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap();
        assert!(started_by(&folder).unwrap().ends_with("Ubisoft Game Launcher/UbisoftConnect.exe"));
    }

    /// A program a recipe names is one that was installed: a file inside its Windows,
    /// wherever links lead, and none of Windows' own.
    #[test]
    #[cfg(unix)]
    fn a_program_a_recipe_names_is_one_that_was_installed() {
        let prefix = root(&dirs("an-app")).join("prefix");
        let drive = prefix.join("drive_c");
        let put = |path: &str| {
            let file = drive.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, "x").unwrap();
            file
        };
        assert!(is_an_app(&prefix, &put("Program Files/App/App.exe")));
        assert!(!is_an_app(&prefix, &drive.join("Program Files/App/None.exe")));
        assert!(!is_an_app(&prefix, &put("Program Files/Windows NT/Accessories/wordpad.exe")));
        let own = put("windows/system32/tool.exe");
        assert!(!is_an_app(&prefix, &own));
        std::os::unix::fs::symlink(&own, drive.join("Program Files/App/Tool.exe")).unwrap();
        assert!(!is_an_app(&prefix, &drive.join("Program Files/App/Tool.exe")));
        std::os::unix::fs::symlink("/bin", drive.join("Program Files/bin")).unwrap();
        assert!(!is_an_app(&prefix, &drive.join("Program Files/bin/sh")));
    }

    /// Another recipe for a program that is installed: what it is told changes with it,
    /// and it is known whether the rest of the recipe needs it installed again.
    #[test]
    fn another_recipe_changes_what_the_program_is_told() {
        let dirs = dirs("set-recipe");
        let folder = root(&dirs).join("app");
        std::fs::create_dir_all(&folder).unwrap();
        let (runner, app) = (Path::new("/umu-run"), folder.join("prefix").join("drive_c/App/App.exe"));
        let recipe = |more: &str| -> crumpet_fetch::runrecipe::RunRecipe {
            serde_json::from_str(&format!(r#"{{"id":"app","name":"App"{more}}}"#)).unwrap()
        };
        let told = || launcher_words(&folder).split_off(2);
        write_launcher_with(&folder, runner, &app, &["-old".to_string()]).unwrap();
        let quiet = recipe(r#","arguments":["-quiet","it's"]"#);
        set_recipe(&folder, Some(&quiet)).unwrap();
        assert_eq!(told(), ["-quiet", "it's"]);
        assert_eq!(started_by(&folder), Some(app.clone()));
        assert!(!needs_installing(&folder, Some(&quiet)) && !needs_installing(&folder, None));
        let same = recipe(r#","program":"drive_c/App/App.exe""#);
        assert!(!needs_installing(&folder, Some(&same)));
        let other = recipe(r#","program":"drive_c/App/Other.exe","arguments":["-other"]"#);
        assert!(needs_installing(&folder, Some(&other)));
        assert!(needs_installing(&folder, Some(&recipe(r#","winetricks":["corefonts"]"#))));
        // (What it says to tell another program is not told to this one.)
        set_recipe(&folder, Some(&other)).unwrap();
        assert_eq!(told(), ["-quiet", "it's"]);
        set_recipe(&folder, None).unwrap();
        assert!(told().is_empty() && recipe_of(&folder).is_none());
        // A game of GOG's says itself what it is told.
        write_launcher_from(&folder, runner, &app, &["-game".to_string()], Some(&folder)).unwrap();
        set_recipe(&folder, Some(&quiet)).unwrap();
        assert_eq!(told(), ["-game"]);
    }

    /// The store's own copy of the launcher is brought up to the version this Crumpet
    /// Market goes with, and kept where that cannot be had.
    #[test]
    #[cfg(unix)]
    fn an_older_launcher_is_fetched_again_and_kept_where_it_cannot_be() {
        use std::os::unix::fs::PermissionsExt;
        struct Away(std::cell::Cell<usize>);
        // (Used by this test's one thread.)
        unsafe impl Sync for Away {}
        unsafe impl Send for Away {}
        impl Http for Away {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                assert_eq!(url, UMU_URL);
                self.0.set(self.0.get() + 1);
                Err(Error::NotFound(url.to_string()))
            }
        }
        let http = Away(std::cell::Cell::new(0));
        let mut dirs = dirs("runner-version");
        let own = root(&dirs).join(".runner").join("umu-run");
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(&own, "x").unwrap();
        // Not allowed to run (it was cut short): as if it were not there.
        std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(find_runner(&dirs), None);
        assert!(runner_to_install_with(&http, &dirs, &mut |_, _| true).is_err());
        // From an earlier version, which wrote none down: asked for again, and still used.
        std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(runner_to_install_with(&http, &dirs, &mut |_, _| true).unwrap(), own);
        assert_eq!(http.0.get(), 2);
        std::fs::write(runner_version(&dirs), "1.0").unwrap();
        assert_eq!(runner_to_install_with(&http, &dirs, &mut |_, _| true).unwrap(), own);
        assert_eq!(http.0.get(), 3);
        // This version: nothing is asked for.
        std::fs::write(runner_version(&dirs), UMU_VERSION).unwrap();
        assert_eq!(runner_to_install_with(&http, &dirs, &mut |_, _| true).unwrap(), own);
        // The system's is the system's to update.
        std::fs::remove_file(&own).unwrap();
        let bin = dirs.cache.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("umu-run"), "x").unwrap();
        dirs.programs = vec![bin.clone()];
        assert_eq!(runner_to_install_with(&http, &dirs, &mut |_, _| true).unwrap(), bin.join("umu-run"));
        assert_eq!(http.0.get(), 3);
    }
}
