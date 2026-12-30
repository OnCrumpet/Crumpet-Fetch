//! Games for older consoles and computers that the person already has as files, in
//! folders they choose, to be started in RetroArch.
//!
//! Nothing is looked for or fetched anywhere: only the chosen folders are read. What
//! system a file is for is told by its ending where only one system has that ending,
//! else by the folder it is in ("snes", "PlayStation"), as other programs for such
//! games sort them, and for a zip by what is in it. A file whose system cannot be told
//! is handed back as such, so that a client can say why it is not listed.
//!
//! [`look`] finds the games RetroArch was always asked for; [`look_at_all`] also those for
//! other programs, which may be whole folders ([`MORE`]). What a game is, who made it and
//! when is [`facts`]'; the folders, which every Crumpet app on the device shares, are kept
//! by [`kept`]. What starts a game, or what is missing for that, is answered by
//! [`starts`], from what [`retroarch`] and [`emulators`] find here.

pub mod emulators;
pub mod facts;
mod folders;
pub mod kept;
pub mod retroarch;
pub mod starts;
mod systems;

pub use systems::{System, MORE, SYSTEMS};

use crate::games::Copy;
use crate::model::SourceKind;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Files that hold others.
const ARCHIVES: [&str; 2] = ["zip", "7z"]; // (not shown)

/// Files of a game on disc (or packed as one) that several systems have.
const DISCS: [&str; 9] = ["cue", "iso", "chd", "ccd", "pbp", "rvz", "img", "mds", "toc"]; // (not shown)

/// Files that name the files a game is made of.
const LISTS: [&str; 5] = ["m3u", "cue", "gdi", "ccd", "toc"]; // (not shown)

/// Folders beside the games that hold something else: what a console started from, saves,
/// pictures.
const NOT_GAMES: [&str; 15] = [
    "bios",
    "firmware",
    "saves",
    "savefiles",
    "states",
    "savestates",
    "screenshots",
    "media",
    "images",
    "videos",
    "manuals",
    "cheats",
    "music",
    "thumbnails",
    "covers",
]; // (not shown)

/// How deep in a chosen folder games are looked for, and how many files are looked at: a
/// whole disk may be chosen by mistake.
const DEEP: usize = 8;
const MANY: usize = 100_000;

/// A game found in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub system: &'static System,
    /// What it is called, without what its file's name says of the region or version.
    pub name: String,
}

/// What the chosen folders hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shelf {
    /// By name.
    pub games: Vec<Found>,
    /// Files that may be games, of a system nothing tells.
    pub unknown: Vec<PathBuf>,
    /// Chosen folders that are not there now: on a drive that is not plugged in, say.
    pub missing: Vec<PathBuf>,
    /// There were more files than are looked at.
    pub too_many: bool,
}

/// The ending of a file's name, in small letters.
fn ending(path: &Path) -> String {
    path.extension().map(|ending| ending.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_default()
}

/// A folder's name as systems' folders are compared: small letters and digits only.
fn plain(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The systems asked for: those of [`look`], or every one.
#[derive(Clone, Copy)]
struct Asked(bool);

impl Asked {
    fn systems(self) -> impl Iterator<Item = &'static System> {
        SYSTEMS.iter().chain(if self.0 { MORE } else { &[] })
    }
}

/// The system a folder of this name holds games of.
fn of_folder(path: &Path, asked: Asked) -> Option<&'static System> {
    let name = plain(&path.file_name()?.to_string_lossy());
    let is = |system: &&System| {
        plain(system.name) == name || plain(system.database) == name || system.folders.contains(&name.as_str())
    };
    asked.systems().find(is)
}

/// The one system whose games end so.
fn of_ending(ending: &str, asked: Asked) -> Option<&'static System> {
    asked.systems().find(|system| system.endings.contains(&ending))
}

/// A Mega Drive game says so in its header. (Notes and manuals end in `.md` too.)
fn says_sega(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let mut said = [0; 16];
    let read = std::fs::File::open(path).and_then(|mut file| {
        file.seek(SeekFrom::Start(0x100))?;
        file.read_exact(&mut said)
    });
    read.is_ok() && said.windows(4).any(|four| four == b"SEGA")
}

/// The names of the files in a zip, read from the list at its end; none where it is not
/// one that can be read.
fn names_in_zip(path: &Path) -> Option<Vec<String>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    // The end of a zip: 22 bytes, and a remark of up to 65535 after them.
    let tail = size.min(22 + 65_535);
    file.seek(SeekFrom::Start(size - tail)).ok()?;
    let mut end = Vec::new();
    file.by_ref().take(tail).read_to_end(&mut end).ok()?;
    let at = end.windows(4).rposition(|four| four == b"PK\x05\x06")?;
    let number = |bytes: &[u8], at: usize, long: usize| -> Option<u64> {
        Some(bytes.get(at..at + long)?.iter().rev().fold(0, |sum, byte| sum << 8 | u64::from(*byte)))
    };
    let (long, start) = (number(&end, at + 12, 4)?, number(&end, at + 16, 4)?);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut list = Vec::new();
    // (A game's zip holds a few files, not a list of megabytes.)
    file.take(long.min(1 << 20)).read_to_end(&mut list).ok()?;
    let mut names = Vec::new();
    let mut at = 0;
    while list.get(at..at + 4) == Some(b"PK\x01\x02") {
        let [name, extra, remark] = [28, 30, 32].map(|part| number(&list, at + part, 2).unwrap_or(0) as usize);
        names.push(String::from_utf8_lossy(list.get(at + 46..at + 46 + name)?).to_string());
        at += 46 + name + extra + remark;
    }
    Some(names)
}

/// What a file turned out to be.
enum Is {
    Game(&'static System),
    /// A game perhaps, of nobody knows which system.
    Unknown,
    Nothing,
}

fn what(path: &Path, folder: Option<&'static System>, asked: Asked) -> Is {
    let ending = ending(path);
    let archive = ARCHIVES.contains(&ending.as_str());
    if let Some(system) = folder.filter(|system| system.takes(&ending) || archive) {
        return match ending.as_str() {
            "md" if !says_sega(path) => Is::Nothing,            // (not shown)
            "exe" if folders::for_windows(path) => Is::Nothing, // (not shown)
            _ => Is::Game(system),
        };
    }
    // (Beside an arcade game's zip lies a folder with its disk, which is a part of it.)
    if folder.is_some_and(|system| system.key == "arcade") {
        return Is::Nothing;
    }
    if let Some(system) = of_ending(&ending, asked) {
        return if ending != "md" || says_sega(path) { Is::Game(system) } else { Is::Nothing };
    }
    if ending == "zip" {
        // (Not shown to be unknown: it was looked into, and may be anything.)
        let names = names_in_zip(path).unwrap_or_default();
        let system = names.iter().map(|name| self::ending(Path::new(name))).filter(|ending| ending != "md");
        return system.into_iter().find_map(|ending| of_ending(&ending, asked)).map_or(Is::Nothing, Is::Game);
    }
    if DISCS.contains(&ending.as_str()) || ending == "7z" {
        return Is::Unknown;
    }
    Is::Nothing
}

/// The most files read out of one list. (The largest there are name a hundred.)
const PARTS: usize = 2000;

/// The files a list of files names, as paths beside it; of a `.ccd`, which names none, the
/// files that go with it.
fn parts(list: &Path) -> Vec<PathBuf> {
    let Some(folder) = list.parent() else { return Vec::new() };
    let ending = ending(list);
    if ending == "ccd" {
        // (".IMG" and ".Img" too: which small letters are capitals is counted through.)
        let written = |part: &str, which: usize| -> String {
            let letter = |(at, c): (usize, char)| if which >> at & 1 == 1 { c.to_ascii_uppercase() } else { c };
            part.chars().enumerate().map(letter).collect()
        };
        let there = |part: &'static str| {
            (0..8).map(move |which| list.with_extension(written(part, which))).filter(|path| path.is_file())
        };
        let mut found: Vec<PathBuf> = there("img").collect();
        if found.is_empty() {
            // (The one it cannot be without: said to be missing.)
            found.push(list.with_extension("img"));
        }
        found.extend(there("sub").chain(there("cue")));
        return found;
    }
    // (A list is short; something else that ends so is not read whole.)
    if std::fs::metadata(list).map_or(true, |about| about.len() > 1 << 20) {
        return Vec::new();
    }
    let text = std::fs::read(list).map(|text| String::from_utf8_lossy(&text).to_string()).unwrap_or_default();
    let named = |line: &str| -> Option<String> {
        let line = line.trim();
        let quoted = || line.split('"').nth(1).map(str::to_string);
        match ending.as_str() {
            "m3u" => (!line.is_empty() && !line.starts_with('#'))
                // ("game.d64|name shown": what is after the bar is not the file's.)
                .then(|| line.split('|').next().unwrap_or(line).to_string()),
            // FILE "track 1.bin" BINARY, or without the quotes.
            "cue" => {
                let rest = line.get(..5).filter(|word| word.eq_ignore_ascii_case("file ")).and(line.get(5..))?;
                quoted().or_else(|| rest.rsplit_once(' ').map(|(name, _)| name.trim().to_string()))
            }
            // 1 0 4 2352 track01.bin 0
            "gdi" => quoted().or_else(|| line.split_whitespace().nth(4).map(str::to_string)),
            // DATAFILE "track 1.bin" 04:02:10. (Of a disc's text, too, much is between quotes.)
            _ => {
                let word = line.split(|c: char| c.is_whitespace() || c == '"').next()?;
                let files = ["FILE", "DATAFILE", "AUDIOFILE"].iter().any(|file| word.eq_ignore_ascii_case(file));
                files.then(quoted).flatten()
            }
        }
    };
    text.lines().filter_map(named).take(PARTS).map(|name| folder.join(name.replace('\\', "/"))).collect()
}

/// The disc a file says it is: "(Disc 2)", "(Disk 2 of 3)", "(CD2)".
fn disc(said: &str) -> Option<u32> {
    let said = said.to_lowercase();
    let rest = ["disc", "disk", "cd", "side"].iter().find_map(|word| said.strip_prefix(word))?.trim_start(); // (not shown)
    let number: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let letter = match rest.as_bytes() {
        [letter @ b'a'..=b'h'] => Some(u32::from(letter - b'a') + 1),
        _ => None,
    };
    number.parse().ok().or(letter)
}

/// A file's name taken apart: what the game is called; everything else it says but which
/// disc it is; and the disc.
fn read_name(stem: &str) -> (String, String, Option<u32>) {
    let (mut name, mut rest, mut which) = (String::new(), String::new(), None);
    let mut said = String::new();
    let mut inside = false;
    for c in stem.chars() {
        match c {
            '(' | '[' if !inside => inside = true,
            ')' | ']' if inside => {
                match disc(&said) {
                    Some(number) => which = Some(number),
                    None => rest.push_str(&format!(" ({said})")),
                }
                said.clear();
                inside = false;
            }
            _ if inside => said.push(c),
            _ => name.push(c),
        }
    }
    // (Never closed: it was no remark.)
    if inside {
        name.push_str(&format!("({said}"));
    }
    if !name.trim().contains(' ') {
        name = name.replace('_', " ");
    }
    let mut name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    // "Lantern Keeper, The - Second Light" is sorted so, and not called so.
    for article in ["The", "A", "An"] {
        let (first, more) = name.split_once(" - ").map_or((name.as_str(), None), |(first, more)| (first, Some(more)));
        if let Some(first) = first.strip_suffix(&format!(", {article}")) {
            name = format!("{article} {first}{}", more.map(|more| format!(" - {more}")).unwrap_or_default());
            break;
        }
    }
    if name.is_empty() {
        name = stem.trim().to_string();
    }
    (name, rest, which)
}

/// The games in the chosen folders for the systems in [`SYSTEMS`], read again each time.
pub fn look(folders: &[PathBuf]) -> Shelf {
    gather(folders, Asked(false))
}

/// Everything in the chosen folders, read again each time: also the games of the systems
/// in [`MORE`], of which some are whole folders. Such a game's path is the folder.
pub fn look_at_all(folders: &[PathBuf]) -> Shelf {
    gather(folders, Asked(true))
}

fn gather(folders: &[PathBuf], asked: Asked) -> Shelf {
    let mut shelf = Shelf::default();
    let mut found: Vec<Loose> = Vec::new();
    let mut named: HashSet<PathBuf> = HashSet::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut files = 0;
    // (The folder a chosen one is in may say it: ".../snes/europe".)
    let start = |folder: &PathBuf| of_folder(folder, asked).or_else(|| of_folder(folder.parent()?, asked));
    let mut waiting: Vec<(PathBuf, Option<&'static System>, usize)> = Vec::new();
    let mut wholes: Vec<folders::Whole> = Vec::new();
    for folder in folders {
        match folder.is_dir() {
            // (Someone may choose the folder of one game: "dos/Ember". Of ScummVM's games any
            // file makes a folder one, so that it cannot be told there.)
            true => {
                let holder = of_folder(folder, asked).is_none().then(|| start(folder)).flatten();
                let holder = holder.filter(|system| system.key == "dos"); // (not shown)
                match asked.0.then(|| folders::whole(folder, holder)).flatten() {
                    Some(game) => wholes.push(game),
                    None => waiting.push((folder.clone(), start(folder), 0)),
                }
            }
            false => shelf.missing.push(folder.clone()),
        }
    }
    while let Some((folder, system, deep)) = waiting.pop() {
        // Once each, whichever way they were come to: chosen twice, or through a link.
        if !std::fs::canonicalize(&folder).is_ok_and(|real| seen.insert(real)) {
            continue;
        }
        // (A .bat that lies with a game for Windows is none for MS-DOS.)
        let no_dos = system.is_some_and(|system| system.key == "dos") && folders::programs(&folder).is_empty();
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                let name = plain(&entry.file_name().to_string_lossy());
                if NOT_GAMES.contains(&name.as_str()) {
                    continue;
                }
                let own = of_folder(&path, asked);
                if let Some(game) = (asked.0 && own.is_none()).then(|| folders::whole(&path, system)).flatten() {
                    // (Counted: each of these was looked into.)
                    files += 1;
                    wholes.push(game);
                } else if deep < DEEP {
                    waiting.push((path.clone(), own.or(system), deep + 1));
                }
                continue;
            }
            files += 1;
            // (A name that is no text could not be handed on.)
            if path.to_str().is_none() {
                shelf.unknown.push(path);
                continue;
            }
            if files > MANY {
                shelf.too_many = true;
                waiting.clear();
                break;
            }
            if no_dos && folders::PROGRAMS.contains(&ending(&path).as_str()) {
                continue;
            }
            let is = what(&path, system, asked);
            if !matches!(is, Is::Nothing) && LISTS.contains(&ending(&path).as_str()) {
                named.extend(parts(&path));
            }
            match is {
                Is::Game(system) => {
                    let name = match system.key {
                        "arcade" => match facts::by_word("arcade", &stem(&path)) {
                            Some(facts::Word::Game(facts)) => Some(facts.name),
                            // (What a machine starts from is no game.)
                            Some(facts::Word::Starts) => continue,
                            None => None,
                        },
                        _ => None,
                    };
                    found.push(Loose { path, system, name });
                }
                Is::Unknown => shelf.unknown.push(path),
                Is::Nothing => {}
            }
        }
    }
    for game in wholes {
        // (Once each, as above; and a name that is no text could not be handed on.)
        if game.path.to_str().is_none() {
            shelf.unknown.push(game.path);
        } else if std::fs::canonicalize(&game.path).is_ok_and(|real| seen.insert(real)) {
            found.push(Loose { path: game.path, system: game.system, name: Some(game.name) });
        }
    }
    found.retain(|game| !named.contains(&game.path));
    shelf.unknown.retain(|path| !named.contains(path));
    shelf.unknown.sort();
    shelf.missing.sort();
    shelf.games = told_apart(found);
    shelf
}

/// A game as it was come upon, with its name where something other than its file says it.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Loose {
    path: PathBuf,
    system: &'static System,
    name: Option<String>,
}

/// Their names. Of a game on several discs only the first is one to start; of two files
/// with the same name (one from each region, say) each is called all its file is.
fn told_apart(mut found: Vec<Loose>) -> Vec<Found> {
    found.sort();
    let mut first: HashMap<(&str, PathBuf, String, String), (u32, usize)> = HashMap::new();
    let mut kept: Vec<(Found, String)> = Vec::new();
    for Loose { path, system, name } in found {
        let mut stem = stem(&path);
        // ("Tidewater.iso.gz", "Tidewater.xiso.iso".)
        for inner in [".iso", ".xiso"].iter().filter(|_| MORE.contains(system)) {
            stem = stem.strip_suffix(inner).map(String::from).unwrap_or(stem);
        }
        let (name, rest, disc) = match name {
            // (Of two sets of one arcade game, or two folders of one game, each says which.)
            Some(name) => (name, format!(" ({stem})"), None),
            None => read_name(&stem),
        };
        let game = Found { system, name: name.clone(), path };
        if let Some(disc) = disc {
            let folder = game.path.parent().unwrap_or(Path::new("")).to_path_buf();
            let of = (system.key, folder, name.clone(), rest.clone());
            if let Some((least, at)) = first.get_mut(&of) {
                if disc < *least {
                    *least = disc;
                    kept[*at].0 = game;
                }
                continue;
            }
            first.insert(of, (disc, kept.len()));
        }
        kept.push((game, format!("{name}{rest}")));
    }
    let mut times: HashMap<(&str, String), usize> = HashMap::new();
    for (game, _) in &kept {
        *times.entry((game.system.key, game.name.to_lowercase())).or_default() += 1;
    }
    let mut games: Vec<Found> = kept
        .into_iter()
        .map(|(game, whole)| match times[&(game.system.key, game.name.to_lowercase())] {
            1 => game,
            _ => Found { name: whole, ..game },
        })
        .collect();
    games.sort_by_cached_key(|game| (game.name.to_lowercase(), game.system.key));
    games
}

/// They as copies for [`crate::games::joined`], with what RetroArch, where it is here,
/// knows of each: its picture, and how long it was played.
pub fn copies(shelf: &Shelf, retroarch: Option<&retroarch::RetroArch>) -> Vec<Copy> {
    let one = |game: &Found| {
        let (played, last) = retroarch.map_or((0, 0), |program| program.played(game));
        let beside = || ["png", "jpg", "jpeg"].map(|ending| game.path.with_extension(ending)); // (not shown)
        let picture = retroarch
            .and_then(|program| program.picture(game))
            .or_else(|| beside().into_iter().find(|picture| picture.is_file()));
        Copy {
            installed: true,
            icon: picture.map(|path| path.display().to_string()).unwrap_or_default(),
            system: game.system.name,
            played,
            last,
            ..Copy::new(SourceKind::Retro, game.path.display().to_string(), &game.name)
        }
    };
    shelf.games.iter().map(one).collect()
}

/// The folders in a folder, by name, for choosing one: without those the system hides.
pub fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let shown = entries.filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'));
    let mut folders: Vec<PathBuf> = shown.map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
    folders.sort_by_cached_key(|path| path.file_name().map(|name| name.to_string_lossy().to_lowercase()));
    folders
}

/// Where to begin choosing: the home folder, and drives that are plugged in.
pub fn places(home: &Path) -> Vec<PathBuf> {
    let user = home.file_name().map(PathBuf::from).unwrap_or_default();
    // (Where desktops put drives, by the system: a folder for each person, or none.)
    let drives = match std::env::consts::OS {
        "windows" => {
            // (Asking for a drive that is not there answers at once. A: and B: are for floppy
            // disks, which would be heard looking.)
            let letters = ('C'..='Z').map(|letter| PathBuf::from(format!("{letter}:\\"))); // (not shown)
            letters.filter(|drive| drive.is_dir()).collect()
        }
        "macos" => folders_in(Path::new("/Volumes")),
        _ => [Path::new("/run/media").join(&user), Path::new("/media").join(&user), "/mnt".into()]
            .iter()
            .flat_map(|place| folders_in(place))
            .collect::<Vec<_>>(),
    };
    std::iter::once(home.to_path_buf()).filter(|home| home.is_absolute()).chain(drives).collect()
}

/// The system of this key, of all that are known.
pub fn system(key: &str) -> Option<&'static System> {
    SYSTEMS.iter().chain(MORE).find(|system| system.key == key)
}

#[cfg(test)]
mod tests;
