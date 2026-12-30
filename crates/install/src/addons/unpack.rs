//! What is in an add-on's file, checked before anything of it is written, and where each
//! of its files goes.
//!
//! Anybody can publish an add-on, so its file is taken for hostile until it has shown
//! otherwise. One wrong name refuses all of it: whoever wrote that name meant something by
//! it, or their tools are broken, and either way the rest is not to be trusted.

use super::games::Build;
use super::Told;
use crumpet_fetch::addons::{kerbal, Luanti, Warcraft};
use crumpet_fetch::error::{Error, Result};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// The most an add-on's file may be, may unpack to, and may hold.
pub(super) const MOST_FETCHED: u64 = 1024 * 1024 * 1024;
const MOST_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MOST_FILES: usize = 30_000;
/// It may unpack to so many times its own size, over what any small file may.
const MOST_TIMES: u64 = 100;
const ANY_MAY: u64 = 64 * 1024 * 1024;
/// How deep its folders go, and how long a path in it is.
const MOST_DEEP: usize = 24;
const MOST_LONG: usize = 400;

pub(super) type Zip = zip::ZipArchive<std::fs::File>;

/// One file in it: its path, in parts that have each been checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub index: usize,
    pub path: Vec<String>,
    pub size: u64,
}

impl Entry {
    fn name(&self) -> &str {
        self.path.last().map_or("", String::as_str)
    }

    fn whole(&self) -> String {
        self.path.join("/")
    }
}

/// A file of the add-on's, and where in the game's folder it goes (`/` between folders).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Going {
    pub entry: Entry,
    pub to: String,
    /// Settings: only put where there are none yet.
    pub settings: bool,
}

/// What of an add-on's file goes where.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Sorted {
    pub files: Vec<Going>,
    /// The folders that are the add-on's alone: nothing else may be in them.
    pub own: BTreeSet<String>,
    /// What it holds that the game has no use for.
    pub left_out: Vec<String>,
}

/// The add-on's file is refused for what is in it.
fn unsafe_file(name: &str, why: &str) -> Error {
    // (What stands there may be written to look like something else.)
    let name: String = name.chars().filter(|c| !c.is_control()).take(120).collect();
    Told::new("This add-on's file isn't safe to unpack, so nothing was installed.")
        .detail(format!("{why} In the file: {name}"))
        .into()
}

fn can_be_run(name: &str) -> Error {
    Told::new("This add-on's file holds a program, so nothing was installed.")
        .detail(format!("Add-ons for this game have no use for programs or scripts of this kind: {name}"))
        .into()
}

pub(super) fn unreadable() -> Error {
    Told::new("This add-on's file could not be read, so nothing was installed.")
        .detail("It is not a zip file, or it is damaged.")
        .action(crumpet_fetch::told::Action::TryAgain)
        .into()
}

pub(super) fn too_large() -> Error {
    Told::new("This add-on's file is larger than an add-on should be, so nothing was installed.").into()
}

fn holds_nothing() -> Error {
    Told::new("There is no add-on for this game in the file, so nothing was installed.").into()
}

/// What is wrong with one part of a path, if anything is, on any system: what one refuses
/// another reads as something else.
pub(super) fn wrong_with(part: &str) -> Option<&'static str> {
    if part.is_empty() || part == "." || part == ".." {
        return Some("A name in it leads out of the add-on's own folder.");
    }
    if part.contains('\\') || part.contains(':') {
        return Some("A name in it is written to lead somewhere else on Windows.");
    }
    if part.chars().any(|c| c.is_control() || matches!(c, '*' | '?' | '"' | '<' | '>' | '|')) {
        return Some("A name in it has characters no file should have.");
    }
    // (Windows drops these, and "WTF." would be "WTF".)
    if part.ends_with(['.', ' ']) || part.starts_with(' ') {
        return Some("A name in it begins or ends in a way Windows changes.");
    }
    // A device, whatever its ending: "aux.lua" is one too.
    let stem = part.split('.').next().unwrap_or(part).trim_end().to_ascii_lowercase();
    let numbered = |of: &str| {
        let rest = stem.strip_prefix(of).map(|rest| rest.chars().collect::<Vec<_>>());
        matches!(rest.as_deref(), Some([c]) if c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'))
    };
    let devices = ["con", "prn", "aux", "nul", "conin$", "conout$", "clock$"]; // (not shown)
    if devices.contains(&stem.as_str()) || numbered("com") || numbered("lpt") {
        return Some("A name in it is one Windows keeps for a device.");
    }
    (part.len() > 240).then_some("A name in it is too long.")
}

/// Everything in the file, with every name and size checked. `fetched` is how large the
/// file itself is.
pub(super) fn look(zip: &mut Zip, fetched: u64) -> Result<Vec<Entry>> {
    if zip.len() > MOST_FILES {
        return Err(too_large());
    }
    // Two of one name, or two that share their bytes: a file meant to be read in two ways,
    // or to unpack to far more than it is.
    if zip.has_duplicate_names() || zip.has_overlapping_entries().map_err(|_| unreadable())? {
        return Err(unsafe_file("", "Its parts overlap, or two have the same name."));
    }
    let mut found = Vec::new();
    // Every file and folder, as Windows and macOS tell them apart (that is, not by their
    // capitals), with how it was written and whether it is a folder.
    let mut seen: HashMap<String, (String, bool)> = HashMap::new();
    let mut total = 0u64;
    for index in 0..zip.len() {
        let entry = zip.by_index_data(index).map_err(|_| unreadable())?;
        let name = entry.name().map_err(|_| unreadable())?.into_owned();
        if entry.encrypted() {
            return Err(unsafe_file(&name, "It is locked with a password."));
        }
        // What kind of file Unix would make of it: a plain one or a folder, or not said.
        let kind = (entry.external_attributes() >> 16) & 0o170000;
        if entry.is_symlink() || !matches!(kind, 0 | 0o100000 | 0o040000) {
            return Err(unsafe_file(&name, "It holds a link or a device."));
        }
        let folder = name.ends_with('/');
        if folder != (kind == 0o040000) && kind != 0 || (folder && entry.size() > 0) {
            return Err(unsafe_file(&name, "It calls something both a file and a folder."));
        }
        let path: Vec<String> = name.strip_suffix('/').unwrap_or(&name).split('/').map(str::to_string).collect();
        if let Some(why) = path.iter().find_map(|part| wrong_with(part)) {
            return Err(unsafe_file(&name, why));
        }
        if path.len() > MOST_DEEP || name.chars().count() > MOST_LONG {
            return Err(unsafe_file(&name, "A name in it is too long."));
        }
        for end in 1..=path.len() {
            let is_folder = folder || end < path.len();
            let written = path[..end].join("/");
            match seen.get(&written.to_lowercase()) {
                // A folder is named once for each thing in it, and spelled one way.
                Some((before, true)) if is_folder && *before == written => {}
                Some(_) => return Err(unsafe_file(&name, "Two names in it differ only in capital letters.")),
                None => {
                    seen.insert(written.to_lowercase(), (written, is_folder));
                }
            }
        }
        total = total.saturating_add(entry.size());
        if total > MOST_BYTES || total > fetched.saturating_mul(MOST_TIMES).saturating_add(ANY_MAY) {
            return Err(too_large());
        }
        if !folder {
            found.push(Entry { index, path, size: entry.size() });
        }
    }
    Ok(found)
}

/// Write one file of it to `dest`, which must not be there, and give its SHA-256. What it
/// said its size was is held to: that is what was checked.
pub(super) fn write(zip: &mut Zip, entry: &Entry, dest: &Path, going: &mut dyn FnMut() -> bool) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    let mut from = zip.by_index(entry.index).map_err(|_| unreadable())?;
    if let Some(folder) = dest.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut to = std::fs::OpenOptions::new().write(true).create_new(true).open(dest)?;
    let mut hash = Sha256::new();
    let mut piece = vec![0u8; 64 * 1024];
    let mut written = 0u64;
    loop {
        let read = from.read(&mut piece).map_err(|_| unreadable())?;
        if read == 0 {
            break;
        }
        written += read as u64;
        if written > entry.size {
            return Err(too_large());
        }
        to.write_all(&piece[..read])?;
        hash.update(&piece[..read]);
        if !going() {
            return Err(Error::Cancelled);
        }
    }
    if written != entry.size {
        return Err(unreadable());
    }
    Ok(crumpet_fetch::http::hex(&hash.finalize()))
}

fn ending(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |(_, end)| end.to_lowercase())
}

/// Code that a program loads: what BepInEx's plug-ins are.
const LIBRARIES: [&str; 3] = ["dll", "so", "dylib"]; // (not shown)

/// Endings by which some system runs a file when it is opened.
const RUN: [&str; 40] = [
    "exe", "com", "scr", "pif", "cpl", "ocx", "sys", "drv", "msi", "msp", "msix", "appx", "bat", "cmd", "ps1", "psm1",
    "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "lnk", "scf", "reg", "inf", "jar", "sh", "bash", "command", "app",
    "desktop", "appimage", "deb", "rpm", "apk", "py", "pl", "rb",
]; // (not shown)

fn is_run(name: &str) -> bool {
    RUN.contains(&ending(name).as_str())
}

fn is_library(name: &str) -> bool {
    // ("libfoo.so.1" is one as well.)
    LIBRARIES.contains(&ending(name).as_str()) || name.to_lowercase().contains(".so.")
}

/// What World of Warcraft reads, and what comes with an add-on for people to read.
const FOR_WARCRAFT: [&str; 17] = [
    "lua", "xml", "toc", "tga", "blp", "png", "jpg", "jpeg", "ttf", "otf", "ogg", "mp3", "wav", "m2", "txt", "md",
    "pdf",
]; // (not shown)
const TO_READ: [&str; 7] = ["license", "licence", "copying", "notice", "readme", "changelog", "authors"]; // (not shown)

/// Is this the file by which World of Warcraft knows the add-on in `folder`? One for a
/// single version of the game has that version's name after a `_` or a `-`.
fn is_toc(folder: &str, name: &str) -> bool {
    let (folder, name) = (folder.to_lowercase(), name.to_lowercase());
    let Some(rest) = name.strip_suffix(".toc").and_then(|stem| stem.strip_prefix(&folder)) else { return false };
    let version = |of: &str| (1..=12).contains(&of.len()) && of.chars().all(|c| c.is_ascii_alphanumeric());
    rest.is_empty() || rest.strip_prefix(['_', '-']).is_some_and(version)
}

/// Where an add-on for World of Warcraft goes, for each version of the game in `versions`.
pub(super) fn for_warcraft(all: &[Entry], versions: &[Warcraft]) -> Result<Sorted> {
    // All of it, also what would not be put anywhere: a file with a program in it is not
    // what it says it is.
    if let Some(program) = all.iter().find(|entry| is_run(entry.name()) || is_library(entry.name())) {
        return Err(can_be_run(&program.whole()));
    }
    let folders: BTreeSet<&str> = all
        .iter()
        .filter(|entry| entry.path.len() == 2 && is_toc(&entry.path[0], &entry.path[1]))
        .map(|entry| entry.path[0].as_str())
        .collect();
    if folders.is_empty() {
        return Err(holds_nothing());
    }
    let mut sorted = Sorted::default();
    let places: Vec<String> = versions.iter().map(|v| format!("{}/Interface/AddOns", v.folder())).collect(); // (not shown)
    for entry in all {
        let known = FOR_WARCRAFT.contains(&ending(entry.name()).as_str())
            || TO_READ.contains(&entry.name().to_lowercase().as_str());
        if entry.path.len() < 2 || !folders.contains(entry.path[0].as_str()) || !known {
            sorted.left_out.push(entry.whole());
            continue;
        }
        for place in &places {
            let to = format!("{place}/{}", entry.whole());
            sorted.files.push(Going { entry: entry.clone(), to, settings: false });
        }
    }
    sorted.own = places.iter().flat_map(|place| folders.iter().map(move |f| format!("{place}/{f}"))).collect();
    Ok(sorted)
}

/// What Balatro and its loaders read, and what comes with a mod for people to read.
const FOR_BALATRO: [&str; 20] = [
    "lua",
    "toml",
    "json",
    "png",
    "jpg",
    "jpeg",
    "ogg",
    "wav",
    "mp3",
    "fs",
    "vs",
    "glsl",
    "ttf",
    "otf",
    "fnt",
    "csv",
    "txt",
    "md",
    "po",
    "lovelyignore",
]; // (not shown)

/// Where a mod for Balatro goes: into a folder of its own among the others, `folder`. Lovely
/// looks for its patches straight in that folder and no deeper, so the folders that only
/// wrap a mod (`Name-main`, as GitHub packs a project) are left away. A file that holds
/// several mods beside each other has a folder for each.
/// \[Tried on the files of some thirty mods, on 2026-12-29.\]
pub(super) fn for_balatro(all: &[Entry], folder: &str) -> Result<Sorted> {
    if let Some(library) = all.iter().find(|entry| is_library(entry.name())) {
        return Err(can_be_run(&library.whole()));
    }
    if let Some(why) = wrong_with(folder) {
        return Err(unsafe_file(folder, why));
    }
    // (A project's own tools and settings, of which the game has no use, are left out: also
    // programs, which are never put anywhere.)
    let hidden = |part: &String| part.starts_with('.') && part != ".lovelyignore"; // (not shown)
    let known = |entry: &&Entry| {
        let name = entry.name().to_lowercase();
        !entry.path.iter().any(hidden) && (FOR_BALATRO.contains(&ending(&name).as_str()) || TO_READ.contains(&&*name))
    };
    let (good, left): (Vec<&Entry>, Vec<&Entry>) = all.iter().partition(known);
    // Is the folder this deep in it a mod's own? A mod's code or its patches lie there.
    let is_a_mod = |top: &[String]| {
        good.iter().filter_map(|entry| entry.path.strip_prefix(top)).any(|rest| match rest {
            [name] => matches!(ending(name).as_str(), "lua" | "json" | "toml"), // (not shown)
            [folder, _, ..] => folder == "lovely",                              // (not shown)
            [] => false,
        })
    };
    let mut top: Vec<String> = Vec::new();
    let tops: Vec<Vec<String>> = loop {
        if is_a_mod(&top) {
            break vec![top];
        }
        let inside = good.iter().filter_map(|entry| entry.path.strip_prefix(top.as_slice()));
        let folders: BTreeSet<&String> = inside.filter(|rest| rest.len() > 1).map(|rest| &rest[0]).collect();
        let below = |name: &String| [top.as_slice(), std::slice::from_ref(name)].concat();
        match folders.into_iter().collect::<Vec<_>>()[..] {
            [only] => top = below(only),
            ref several => break several.iter().map(|name| below(name)).filter(|top| is_a_mod(top)).collect(),
        }
    };
    let mut sorted = Sorted { left_out: left.into_iter().map(Entry::whole).collect(), ..Sorted::default() };
    let several = tops.len() > 1;
    for entry in good {
        let Some(top) = tops.iter().find(|top| entry.path.starts_with(top)) else {
            sorted.left_out.push(entry.whole());
            continue;
        };
        let own = if several { top.last().map_or(folder, String::as_str) } else { folder };
        let own = format!("Mods/{own}"); // (not shown)
        let to = format!("{own}/{}", entry.path[top.len()..].join("/"));
        sorted.own.insert(own);
        sorted.files.push(Going { entry: entry.clone(), to, settings: false });
    }
    match sorted.files.is_empty() {
        true => Err(holds_nothing()),
        false => Ok(sorted),
    }
}

/// Lovely is one library, by the name of one of Windows' own, which the game loads in its
/// place. Nothing else belongs beside the game.
pub(super) const LOVELY: &str = "winmm.dll"; // (not shown)

pub(super) fn for_lovely(all: &[Entry]) -> Result<Sorted> {
    if let Some(other) =
        all.iter().find(|entry| (is_run(entry.name()) || is_library(entry.name())) && entry.whole() != LOVELY)
    {
        return Err(can_be_run(&other.whole()));
    }
    let (loader, left): (Vec<&Entry>, Vec<&Entry>) = all.iter().partition(|entry| entry.whole() == LOVELY);
    let going = |entry: &&Entry| Going { entry: (*entry).clone(), to: LOVELY.to_string(), settings: false };
    match loader.is_empty() {
        true => Err(holds_nothing()),
        false => Ok(Sorted {
            files: loader.iter().map(going).collect(),
            own: BTreeSet::new(),
            left_out: left.into_iter().map(Entry::whole).collect(),
        }),
    }
}

/// Where a mod for Hollow Knight goes: all of it into a folder of its own among the others, in
/// `mods`. The Modding API loads the libraries that lie straight in that folder, so one that
/// has its own folder around them loses that.
/// \[Thirty-three mods of the list were looked into on 2026-12-29: each has them on top.\]
pub(super) fn for_hollow_knight(all: &[Entry], mods: &str, folder: &str) -> Result<Sorted> {
    if let Some(program) = all.iter().find(|entry| is_run(entry.name())) {
        return Err(can_be_run(&program.whole()));
    }
    if let Some(why) = wrong_with(folder) {
        return Err(unsafe_file(folder, why));
    }
    let library = |entry: &&Entry| ending(entry.name()) == "dll"; // (not shown)
    let depth = all.iter().filter(library).map(|entry| entry.path.len() - 1).min().ok_or_else(holds_nothing)?;
    let around: BTreeSet<&[String]> = all.iter().map(|entry| &entry.path[..depth.min(entry.path.len() - 1)]).collect();
    let (1, Some(top)) = (around.len(), around.first()) else { return Err(holds_nothing()) };
    let own = format!("{mods}/{folder}");
    let going = |entry: &Entry| {
        let to = format!("{own}/{}", entry.path[top.len()..].join("/"));
        Going { entry: entry.clone(), to, settings: false }
    };
    Ok(Sorted { files: all.iter().map(going).collect(), own: BTreeSet::from([own.clone()]), left_out: Vec::new() })
}

/// The Modding API: libraries, and what describes them, beside the game's own in `managed`.
pub(super) fn for_the_modding_api(all: &[Entry], managed: &str) -> Result<Sorted> {
    if let Some(program) = all.iter().find(|entry| is_run(entry.name())) {
        return Err(can_be_run(&program.whole()));
    }
    let known = |entry: &&Entry| entry.path.len() == 1 && (is_library(entry.name()) || ending(entry.name()) == "xml"); // (not shown)
    let (good, left): (Vec<&Entry>, Vec<&Entry>) = all.iter().partition(known);
    if !good.iter().any(|entry| entry.name() == super::games::CODE) {
        return Err(holds_nothing());
    }
    let going =
        |entry: &Entry| Going { to: format!("{managed}/{}", entry.name()), entry: entry.clone(), settings: false };
    Ok(Sorted {
        files: good.into_iter().map(going).collect(),
        own: BTreeSet::new(),
        left_out: left.into_iter().map(Entry::whole).collect(),
    })
}

/// Where something for Luanti goes: into a folder of its own among the others of its kind. It
/// is on top of the file or in the one folder there, and is known by the files that Luanti's
/// own program knows it by (`pkgmgr.lua`, read on 2026-12-29).
pub(super) fn for_luanti(all: &[Entry], kind: Luanti, folder: &str) -> Result<Sorted> {
    if let Some(why) = wrong_with(folder) {
        return Err(unsafe_file(folder, why));
    }
    let is_at = |top: &[String]| {
        let has =
            |name: &str| all.iter().any(|entry| matches!(entry.path.strip_prefix(top), Some([one]) if one == name));
        // (The first that is there says what it is, whatever else is.)
        let known = [
            ("init.lua", Luanti::Mod),
            ("modpack.conf", Luanti::Mod),
            ("modpack.txt", Luanti::Mod),
            ("game.conf", Luanti::Game),
            ("texture_pack.conf", Luanti::Texture),
        ]; // (not shown)
        known.into_iter().find(|(name, _)| has(name)).map(|(_, kind)| kind)
    };
    let tops: BTreeSet<&[String]> = all.iter().map(|entry| &entry.path[..entry.path.len().min(2) - 1]).collect();
    let around: &[String] = match tops.iter().collect::<Vec<_>>()[..] {
        [one] if is_at(&[]).is_none() => one,
        _ => &[],
    };
    // (Older texture packs have nothing that says what they are.)
    if is_at(around) != Some(kind) && !(kind == Luanti::Texture && is_at(around).is_none()) {
        return Err(holds_nothing());
    }
    let into = match kind {
        Luanti::Game => "games",       // (not shown)
        Luanti::Mod => "mods",         // (not shown)
        Luanti::Texture => "textures", // (not shown)
    };
    let own = format!("{into}/{folder}");
    // (A project's own tools and settings, of which Luanti has no use, are left out: also
    // programs, which are never put anywhere.)
    let known = |entry: &&Entry| {
        let hidden = entry.path.iter().any(|part| part.starts_with('.'));
        !hidden && !is_run(entry.name()) && !is_library(entry.name())
    };
    let (good, left): (Vec<&Entry>, Vec<&Entry>) = all.iter().partition(known);
    let going = |entry: &&Entry| {
        let to = format!("{own}/{}", entry.path[around.len()..].join("/"));
        Going { entry: (*entry).clone(), to, settings: false }
    };
    match good.is_empty() {
        true => Err(holds_nothing()),
        false => Ok(Sorted {
            files: good.iter().map(going).collect(),
            left_out: left.into_iter().map(Entry::whole).collect(),
            own: BTreeSet::from([own]),
        }),
    }
}

/// Kerbal Space Program's own folders that mods put files into: none is ever one of a mod's
/// files.
const FOLDERS_THERE: [&str; 8] = [
    "GameData",
    "Ships",
    "Ships/VAB",
    "Ships/SPH",
    "Ships/Script",
    "Ships/@thumbs",
    "Ships/@thumbs/VAB",
    "Ships/@thumbs/SPH",
]; // (not shown)

/// Where a mod for Kerbal Space Program goes, by the rules that came with it. What they don't
/// name is left out. Folders are shared between mods there, so none is this one's alone.
pub(super) fn for_kerbal(all: &[Entry], rules: &[kerbal::Rule]) -> Result<Sorted> {
    let paths: Vec<String> = all.iter().map(Entry::whole).collect();
    let places = kerbal::places(rules, &paths).ok_or_else(holds_nothing)?;
    let mut sorted = Sorted::default();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    for (index, to) in places {
        let entry = &all[index];
        // (The rules come from the list, and make names of what is in the file.)
        if let Some(why) = to.split('/').find_map(wrong_with) {
            return Err(unsafe_file(&to, why));
        }
        if is_run(entry.name()) || is_run(to.rsplit('/').next().unwrap_or_default()) {
            return Err(can_be_run(&entry.whole()));
        }
        let low = to.to_lowercase();
        if FOLDERS_THERE.iter().chain(&kerbal::GAMES_OWN).any(|folder| low == folder.to_lowercase()) {
            return Err(unsafe_file(&entry.whole(), "It would take the place of one of the game's own folders."));
        }
        if kerbal::GAMES_OWN.iter().any(|own| low.starts_with(&format!("{}/", own.to_lowercase()))) {
            return Err(unsafe_file(&entry.whole(), "It would go among the game's own files."));
        }
        if !taken.insert(low) {
            return Err(unsafe_file(&entry.whole(), "Two of its files would go to the same place."));
        }
        sorted.files.push(Going { entry: entry.clone(), to, settings: false });
    }
    let placed: BTreeSet<usize> = sorted.files.iter().map(|going| going.entry.index).collect();
    sorted.left_out = all.iter().filter(|entry| !placed.contains(&entry.index)).map(Entry::whole).collect();
    match sorted.files.is_empty() {
        true => Err(holds_nothing()),
        false => Ok(sorted),
    }
}

/// The one file of an add-on that is not packed, as a zip with that file in it: so that it is
/// checked and put in as every other. None for one that is no single library.
pub(super) fn packed(file: &Path, name: &str) -> Result<Option<std::path::PathBuf>> {
    use std::io::Read;
    let mut from = std::fs::File::open(file)?;
    let mut start = [0u8; 2];
    // (A library for Windows, and for Unity on any system, begins so.)
    if ending(name) != "dll" || from.read_exact(&mut start).is_err() || start != *b"MZ" {
        return Ok(None);
    }
    let packed = file.with_extension("packed"); // (not shown)
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&packed)?);
    let broken = |e: zip::result::ZipError| Error::Io(std::io::Error::other(e));
    let how = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file(name, how.large_file(true)).map_err(broken)?;
    std::io::copy(&mut start.chain(from), &mut zip)?;
    zip.finish().map_err(broken)?;
    Ok(Some(packed))
}

/// Where a plug-in for BepInEx goes, by the rules Thunderstore's own programs follow: a
/// folder called after one of BepInEx's goes into that one, under the add-on's full name;
/// what is in no such folder goes beside its plug-ins, without the folders it was in.
pub(super) fn for_bepinex(all: &[Entry], full_name: &str) -> Result<Sorted> {
    if let Some(program) = all.iter().find(|entry| is_run(entry.name())) {
        return Err(can_be_run(&program.whole()));
    }
    let mut sorted = Sorted::default();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    for entry in all {
        let folders = &entry.path[..entry.path.len() - 1];
        let known = folders.iter().enumerate().find_map(|(at, folder)| {
            let low = folder.to_lowercase();
            let one = ["plugins", "patchers", "core", "monomod", "config"].into_iter().find(|known| *known == low)?; // (not shown)
            Some((one, entry.path[at + 1..].join("/")))
        });
        let (into, rest) = known.unwrap_or_else(|| {
            let name = entry.name().to_string();
            (if name.to_lowercase().ends_with(".mm.dll") { "monomod" } else { "plugins" }, name)
        });
        let settings = into == "config";
        let to = match settings {
            true => format!("BepInEx/{into}/{rest}"), // (not shown)
            false => {
                let own = format!("BepInEx/{into}/{full_name}"); // (not shown)
                sorted.own.insert(own.clone());
                format!("{own}/{rest}")
            }
        };
        if !taken.insert(to.to_lowercase()) {
            return Err(unsafe_file(&entry.whole(), "Two of its files would go to the same place."));
        }
        sorted.files.push(Going { entry: entry.clone(), to, settings });
    }
    // Pictures and words alone (a pack that only names others) are nothing to install.
    match sorted.files.is_empty() {
        true => Err(holds_nothing()),
        false => Ok(sorted),
    }
}

/// The scripts a pack of BepInEx starts a game for Linux or a Mac with.
pub(super) const START: [&str; 2] = ["start_game_bepinex.sh", "run_bepinex.sh"]; // (not shown)

/// Where BepInEx itself goes: the pack's inner folder, onto the game's. Only the loader's
/// own files, by name: the game's folder is no place for anything else.
/// \[The packs for Valheim (5.4.2202) and for many games (5.4.2100) were looked into on
/// 2026-12-29; those for games built with IL2CPP were not.\]
pub(super) fn for_the_loader(all: &[Entry], build: Build) -> Result<Sorted> {
    const FILES: [&str; 8] = [
        "winhttp.dll",
        "doorstop_config.ini",
        ".doorstop_version",
        "libdoorstop.so",
        "libdoorstop.dylib",
        "start_server_bepinex.sh",
        START[0],
        START[1],
    ]; // (not shown)
    const FOLDERS: [&str; 4] = ["doorstop_libs", "dotnet", "corlibs", "unstripped_corlib"]; // (not shown)
                                                                                            // (Plug-ins have files in these too, also in core: they are never the loader's alone.)
    const SHARED: [&str; 4] = ["plugins", "patchers", "monomod", "core"]; // (not shown)

    // The folder that has BepInEx/core in it: the pack's own, or the top.
    let tops: BTreeSet<&[String]> = all
        .iter()
        .filter_map(|entry| {
            let at = entry.path.windows(2).position(|two| two[0] == "BepInEx" && two[1] == "core")?; // (not shown)
            (at + 2 < entry.path.len()).then(|| &entry.path[..at])
        })
        .collect();
    let top = match tops.iter().collect::<Vec<_>>()[..] {
        [top] if top.len() <= 1 => *top,
        _ => return Err(holds_nothing()),
    };
    let mut sorted = Sorted::default();
    for entry in all {
        let inner = entry.path.strip_prefix(top).unwrap_or_default();
        let parts: Vec<&str> = inner.iter().map(String::as_str).collect();
        let (known, own) = match parts[..] {
            [name] => (FILES.contains(&name), None),
            ["BepInEx", _] => (true, None),            // (not shown)
            ["BepInEx", "config", ..] => (true, None), // (not shown)
            ["BepInEx", folder, ..] if SHARED.contains(&folder) => (true, None), // (not shown)
            ["BepInEx", folder, ..] => (true, Some(format!("BepInEx/{folder}"))), // (not shown)
            [folder, ..] => (FOLDERS.contains(&folder), Some(folder.to_string())),
            [] => (false, None),
        };
        // (dotnet and doorstop_libs hold libraries; the scripts are those named above.)
        let script = parts.len() == 1 && known;
        if (is_run(entry.name()) && !script) || (is_library(entry.name()) && !known) {
            return Err(can_be_run(&entry.whole()));
        }
        if !known {
            sorted.left_out.push(entry.whole());
            continue;
        }
        sorted.own.extend(own);
        let settings = parts.len() > 2 && parts[1] == "config"; // (not shown)
        sorted.files.push(Going { entry: entry.clone(), to: parts.join("/"), settings });
    }
    // What lets it into the game is another file on each system. Without it the game would
    // start as if nothing had been installed.
    let has = |name: &str| sorted.files.iter().any(|file| file.to == name);
    let library = |end: &str| sorted.files.iter().any(|file| file.to.contains("libdoorstop") && file.to.ends_with(end));
    let script = START.iter().any(|name| has(name));
    let fits = match build {
        Build::Windows | Build::Proton => has("winhttp.dll"), // (not shown)
        Build::Linux => script && library(".so"),
        Build::Mac => script && library(".dylib"),
    };
    match fits {
        true => Ok(sorted),
        false => Err(Told::new("This pack of BepInEx isn't made for the version of the game on this device.").into()),
    }
}
