//! What the person has in a game's folder (saved games, settings a game keeps beside itself),
//! moved into the folder of the version that takes its place.
//!
//! A game mostly looks for these beside the program that starts it, and from one version to the
//! next that program may lie somewhere else: in a folder called after the version
//! ("Glasswing-1.0"), in no folder at all, one folder deeper. So the program's old folder is
//! paired with its new one, the folders around them with each other, and what lay in the one is
//! moved into the other.
//!
//! **Whose a file is.** A game brings files of its own, and the person plays into some of them:
//! an empty `save.dat`, a `config.ini`. So what a game brought is written down when it is
//! unpacked, in its folder (see `Brought`). A file that is still as a version brought it is the
//! game's, and the new version's takes its place. Every other one is the person's and is kept,
//! whatever the new version brings.
//!
//! **Two of the same name** are both kept, the newest under the name the game reads and the
//! other beside it: "save.dat (older)", or "save.dat (came with the game)" for one nobody has
//! played into.
//!
//! **Cut short anywhere** (the power goes, the program is killed), everything is in the old
//! folder or in the new one, and doing it again brings the rest. Between two disks a file is
//! copied whole and then deleted.
//!
//! For a game unpacked before this was written down, all there is to go by is when its files
//! were written: see `Written`.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The list of what a game brought, in the game's folder: it goes where the folder goes.
pub(super) const LIST: &str = ".crumpet-files"; // (not shown)

/// A file being copied from another disk, until all of it is there.
const COMING: &str = ".crumpet-coming"; // (not shown)

/// What is put behind the name of the one of two that the game does not read.
const OLDER: &str = "older"; // (not shown)
const CAME: &str = "came with the game"; // (not shown)

/// The most a file can hold that the game brought, the person's changes are in, and that is
/// still used in place of the new version's: a larger one is not a save, but a part of the
/// game that changed itself. (It is kept beside the new one.)
const LARGEST_SAVE: u64 = 64 * 1024 * 1024;

/// The most that is read of a list: many times what the largest game needs.
const LONGEST_LIST: u64 = 1024 * 1024 * 1024;

/// What a Mac adds to an archive, beside what was put in.
fn macs(name: &str) -> bool {
    name.starts_with("._") || matches!(name, "__MACOSX" | ".DS_Store") // (not shown)
}

/// What neither the game nor the person has any use for, in the game's folder itself.
fn nobodys(name: &str) -> bool {
    macs(name) || name == LIST || name == COMING
}

/// The one folder that all of a game is in, where it is: many an archive holds one folder and
/// nothing beside it, but for what a Mac adds.
pub(super) fn only_folder(of: &Path) -> Option<PathBuf> {
    let mut inside =
        std::fs::read_dir(of).ok()?.flatten().filter(|entry| !nobodys(&entry.file_name().to_string_lossy()));
    let only = inside.next().filter(|only| only.file_type().is_ok_and(|kind| kind.is_dir()))?;
    inside.next().is_none().then(|| only.path())
}

/// A file as a game brought it.
#[derive(Clone, PartialEq)]
struct Came {
    size: u64,
    /// When it was written, in nanoseconds: while that is the same, it need not be read.
    written: u128,
    sum: u32,
}

/// The files a game brought, in this version and in those before it, by their names. (Not by
/// their folders: a version may lay them out in another way, and what came with the game is
/// still not the person's.)
#[derive(Default)]
pub(super) struct Brought(HashMap<String, Vec<Came>>);

impl Brought {
    /// This file was just written whole, and adds up to `sum` (a CRC-32, as in a zip).
    pub(super) fn add(&mut self, file: &Path, sum: u32) -> std::io::Result<()> {
        let there = std::fs::metadata(file)?;
        self.put(name_in_list(file), Came { size: there.len(), written: nanoseconds(&there), sum });
        Ok(())
    }

    /// The same for a file that was not taken out of something: read once more for its sum.
    pub(super) fn add_read(&mut self, file: &Path) -> std::io::Result<()> {
        self.add(file, sum_of(file)?)
    }

    fn put(&mut self, name: String, came: Came) {
        let of_name = self.0.entry(name).or_default();
        if !of_name.iter().any(|known| (known.size, known.sum) == (came.size, came.sum)) {
            of_name.push(came);
        }
    }

    /// The list in a game's folder, if there is one and all of it.
    fn of(folder: &Path) -> Option<Brought> {
        let path = folder.join(LIST);
        std::fs::symlink_metadata(&path).ok().filter(|there| there.is_file())?;
        let mut lines = std::io::BufReader::new(std::fs::File::open(path).ok()?.take(LONGEST_LIST)).lines();
        let wanted: usize = lines.next()?.ok()?.strip_prefix("files ")?.parse().ok()?;
        let mut brought = Brought::default();
        let mut read = 0;
        for line in lines {
            let line = line.ok()?;
            let mut parts = line.splitn(4, ' ');
            let (size, written) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
            let sum = u32::from_str_radix(parts.next()?, 16).ok()?;
            // (As it is: what is read here was a list without doubles when it was written.)
            brought.0.entry(parts.next()?.to_string()).or_default().push(Came { size, written, sum });
            read += 1;
        }
        (read == wanted).then_some(brought)
    }

    /// Write the list into the game's folder. Whole or not at all: a game's changed files
    /// would be taken for the person's where half of it is missing.
    fn write(&self, folder: &Path) -> std::io::Result<()> {
        let (path, coming) = (folder.join(LIST), folder.join(COMING));
        // (What a game itself has by these names is no list, nor a way to write elsewhere.)
        for own in [&path, &coming] {
            let there = std::fs::symlink_metadata(own);
            match there.map(|there| there.is_dir()) {
                Ok(true) => std::fs::remove_dir_all(own)?,
                Ok(false) if own == &coming => std::fs::remove_file(own)?,
                _ => {}
            }
        }
        let mut list = std::io::BufWriter::new(std::fs::File::create(&coming)?);
        writeln!(list, "files {}", self.0.values().map(Vec::len).sum::<usize>())?;
        for (name, all) in &self.0 {
            for Came { size, written, sum } in all {
                writeln!(list, "{size} {written} {sum:08x} {name}")?;
            }
        }
        list.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(coming, path)
    }

    /// Write into the folder of a version that is not in its place yet what it brought, and
    /// what those before it did, the last of which is in `before`: a file that one of them
    /// brought and this one does not goes along, and is the game's still.
    pub(super) fn write_with(mut self, before: &Path, fresh: &Path) -> std::io::Result<()> {
        for (name, all) in Brought::of(before).unwrap_or_default().0 {
            all.into_iter().for_each(|came| self.put(name.clone(), came));
        }
        self.write(fresh)
    }

    /// Say of these files too, which are about to be laid over a game, that they are not the
    /// person's. (Where it is not known what the game brought, that stays so: a list of these
    /// alone would make everything else theirs.)
    pub(super) fn join_list_of(self, game: &Path) -> std::io::Result<()> {
        let Some(mut known) = Brought::of(game) else { return Ok(()) };
        for (name, all) in self.0 {
            // (Each as it is now, though the same was there before: its time is another.)
            known.0.entry(name).or_default().extend(all);
        }
        known.write(game)
    }

    /// Is this file as a version brought it?
    fn has(&self, file: &Path, there: &std::fs::Metadata) -> bool {
        let name = name_in_list(file);
        let same_size = || self.0.get(&name).into_iter().flatten().filter(|came| came.size == there.len());
        let written = nanoseconds(there);
        // (A folder that was copied has other times.)
        same_size().any(|came| came.written == written)
            || same_size().next().is_some() && sum_of(file).is_ok_and(|sum| same_size().any(|came| came.sum == sum))
    }
}

/// A file's name as it is in a list: without what was put behind it where two had it.
fn name_in_list(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let own = name.rsplit_once(" (").filter(|(_, behind)| behind.starts_with(CAME)).map_or(&*name, |(own, _)| own);
    own.replace(char::is_control, "\u{fffd}")
}

fn nanoseconds(there: &std::fs::Metadata) -> u128 {
    let written = there.modified().ok().and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok());
    written.unwrap_or_default().as_nanos()
}

fn sum_of(file: &Path) -> std::io::Result<u32> {
    let mut file = std::fs::File::open(file)?;
    let mut sum = flate2::Crc::new();
    let mut piece = vec![0u8; 256 * 1024];
    loop {
        match file.read(&mut piece)? {
            0 => return Ok(sum.sum()),
            read => sum.update(&piece[..read]),
        }
    }
}

/// When a game was unpacked of which there is no list: from the first of its files to the last.
/// They were written one right after another, so most of a game's files have no more between
/// them than writing them took. What was written at another time may be the person's.
struct Written(SystemTime, SystemTime);

impl Written {
    fn of(folder: &Path) -> Written {
        let mut times = Vec::new();
        let mut folders = vec![folder.to_path_buf()];
        while let Some(here) = folders.pop() {
            for entry in std::fs::read_dir(here).into_iter().flatten().flatten() {
                let Ok(there) = entry.metadata() else { continue };
                match there.modified() {
                    _ if there.is_dir() => folders.push(entry.path()),
                    Ok(at) if there.is_file() => times.push((at, there.len())),
                    _ => {}
                }
            }
        }
        times.sort_unstable();
        let mut most = (0, Written(SystemTime::UNIX_EPOCH, SystemTime::UNIX_EPOCH));
        let mut now = 0;
        for (index, (at, size)) in times.iter().enumerate() {
            // A slow disk takes a second for a megabyte.
            let took = Duration::from_secs(3 + size / 1_000_000);
            let goes_on = index > 0 && at.duration_since(times[index - 1].0).is_ok_and(|since| since <= took);
            now = if goes_on { now + 1 } else { 1 };
            if now > most.0 {
                most = (now, Written(times[index + 1 - now].0, *at));
            }
        }
        most.1
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Whose {
    TheGames,
    ThePersons,
    /// It was written after the game was unpacked, which is all that is known.
    PerhapsThePersons,
}

/// A version's folder, the program in it that starts the game (by its place there, where that
/// is known), and what is known of the files that came with it.
pub(super) struct Version<'a> {
    folder: &'a Path,
    program: Option<PathBuf>,
    brought: Result<Brought, Written>,
}

impl Version<'_> {
    pub(super) fn of(folder: &Path, program: Option<PathBuf>) -> Version<'_> {
        Version { folder, program, brought: Brought::of(folder).ok_or_else(|| Written::of(folder)) }
    }

    /// The folder its program is in, by its place in the game's. (Not through a link: what is
    /// moved there, or from there, would not be in the game's folder.)
    fn starts_in(&self) -> Option<PathBuf> {
        let program = self.program.as_deref()?;
        let inside = program.parent()?;
        let mut at = self.folder.to_path_buf();
        let real = inside.components().all(|part| {
            at.push(part);
            matches!(part, std::path::Component::Normal(_)) && is_folder(&at)
        });
        (real && self.folder.join(program).is_file()).then(|| inside.to_path_buf())
    }

    fn whose(&self, inside: &Path) -> Whose {
        let path = self.folder.join(inside);
        let Ok(there) = std::fs::symlink_metadata(&path) else { return Whose::ThePersons };
        if there.file_type().is_symlink() {
            // A game's own links never lead out of it (see `gog::make_links`).
            let inside = std::fs::read_link(&path).is_ok_and(|to| super::gog::stays_inside(inside, &to));
            return if inside { Whose::TheGames } else { Whose::ThePersons };
        }
        match &self.brought {
            Ok(brought) if brought.has(&path, &there) => Whose::TheGames,
            Ok(_) => Whose::ThePersons,
            Err(Written(from, to)) => match there.modified() {
                Ok(at) if *from <= at && at <= *to => Whose::TheGames,
                _ => Whose::PerhapsThePersons,
            },
        }
    }

    /// Is there anything in this folder that may be the person's?
    fn holds_theirs(&self, inside: &Path) -> bool {
        let Ok(entries) = std::fs::read_dir(self.folder.join(inside)) else { return true };
        entries.into_iter().any(|entry| {
            let Ok(entry) = entry else { return true };
            let here = inside.join(entry.file_name());
            match is_folder(&entry.path()) {
                true => self.holds_theirs(&here),
                false => self.whose(&here) != Whose::TheGames,
            }
        })
    }
}

/// A folder itself, not a link to one.
fn is_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|there| there.is_dir())
}

pub(super) fn is_there(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// How it went.
#[derive(Default)]
pub(super) struct Carried {
    /// The old folder still holds something of the person's that could not be moved. Where it
    /// does not, all that is left there is what came with the game.
    pub left: bool,
    /// What was kept under another name since two had the same, by where it is now.
    pub beside: Vec<PathBuf>,
}

/// Move everything of the person's from the `old` version's folder into the `new` one's, which
/// is in its place. Links are moved as links, never followed.
pub(super) fn carry_over(old: Version, new: Version) -> Carried {
    let (from, to) = match (old.starts_in(), new.starts_in()) {
        (Some(from), Some(to)) => (from, to),
        _ => by_their_only_folders(old.folder, new.folder),
    };
    let mut moving = Moving { was: old, is: new, moved: HashSet::new(), carried: Carried::default() };
    let mut done = None;
    for (from, to) in pairs(from, to) {
        moving.folder(&from, &to, done.as_deref());
        done = Some(from);
    }
    moving.carried
}

/// The two folders to pair where what starts one of the versions is not known.
fn by_their_only_folders(old: &Path, new: &Path) -> (PathBuf, PathBuf) {
    let (mut from, mut to) = (PathBuf::new(), PathBuf::new());
    for _ in 0..3 {
        let (here, there) = (old.join(&from), new.join(&to));
        let one = only_folder(&here).and_then(|one| Some(PathBuf::from(one.file_name()?)));
        let other = only_folder(&there).and_then(|other| Some(PathBuf::from(other.file_name()?)));
        match (one, other) {
            (Some(one), Some(other)) => (from, to) = (from.join(one), to.join(other)),
            // One of the two was packed without such a folder.
            (Some(one), None) if !there.join(&one).is_dir() => return (from.join(one), to),
            (None, Some(other)) if !here.join(&other).is_dir() => return (from, to.join(other)),
            _ => break,
        }
    }
    (from, to)
}

/// `from` and `to`, and then each folder around `from`, up to the game's own, with the one of
/// the new version that is in its place.
fn pairs(mut from: PathBuf, mut to: PathBuf) -> Vec<(PathBuf, PathBuf)> {
    let mut pairs = vec![(from.clone(), to.clone())];
    // "Glasswing-1.0/bin" and "Glasswing-1.1/bin": the folders around them are the same too.
    while from.file_name().is_some() && from.file_name() == to.file_name() {
        from.pop();
        to.pop();
        pairs.push((from.clone(), to.clone()));
    }
    while from.pop() {
        let deep = from.components().count();
        pairs.push((from.clone(), to.components().take(deep).collect()));
    }
    pairs
}

struct Moving<'a> {
    was: Version<'a>,
    is: Version<'a>,
    /// What was moved into the new version, by its place there: no part of it.
    moved: HashSet<PathBuf>,
    carried: Carried,
}

impl Moving<'_> {
    /// Move what is in the folder `from` of the old version into `to` of the new one, but for
    /// the folder `done`, which was gone through before.
    fn folder(&mut self, from: &Path, to: &Path, done: Option<&Path>) {
        // (Read to its end before anything is taken out of it.)
        let entries = std::fs::read_dir(self.was.folder.join(from)).and_then(|all| all.collect::<Result<Vec<_>, _>>());
        let Ok(entries) = entries else {
            self.carried.left = true;
            return;
        };
        for entry in entries {
            let name = entry.file_name();
            let here = from.join(&name);
            let nobodys = from.as_os_str().is_empty() && nobodys(&name.to_string_lossy());
            if !nobodys && name != COMING && done != Some(here.as_path()) {
                self.one(&here, &to.join(name));
            }
        }
    }

    fn one(&mut self, here: &Path, to: &Path) {
        let there = |inside: &Path| std::fs::symlink_metadata(self.is.folder.join(inside)).ok().map(|it| it.is_dir());
        // What the new version has where this was, though it would go somewhere else.
        // (Something moved before it is no part of the new version.)
        let brought = there(here).filter(|_| here != to && !self.is_moved(here));
        match (is_folder(&self.was.folder.join(here)), there(to)) {
            (true, Some(true)) => self.folder(here, to, None),
            // Only what the new version does not bring in that folder goes on.
            (true, None) if brought == Some(true) => {
                let made = self.is.folder.join(to);
                match std::fs::create_dir(&made) {
                    Ok(()) => self.folder(here, to, None),
                    Err(_) => self.carried.left = true,
                }
                // (It goes again where nothing came into it.)
                let _ = std::fs::remove_dir(made);
            }
            (true, None) => self.put(here, to),
            // What was put aside for the person's own, in the version before: this one has its own.
            (false, None) if came_with(here) && self.was.whose(here) == Whose::TheGames => {}
            (false, None) if brought == Some(false) => self.either(here, here),
            (false, None) => self.put(here, to),
            (false, Some(false)) => self.either(here, to),
            // A folder where the new version has a file, or the other way round.
            (true, Some(false)) if self.was.holds_theirs(here) => self.beside(here, to),
            (false, Some(true)) if self.was.whose(here) != Whose::TheGames => self.beside(here, to),
            _ => {}
        }
    }

    /// Both versions have a file (or a link) by this name: the old one's is `here`, and the new
    /// one's is at `to`.
    fn either(&mut self, here: &Path, to: &Path) {
        let (from, place) = (self.was.folder.join(here), self.is.folder.join(to));
        let was = self.was.whose(here);
        if was == Whose::TheGames || is_same(&from, &place) {
            return;
        }
        let nobodys = self.is.whose(to) == Whose::TheGames;
        let is_the_one = match nobodys {
            true => was == Whose::ThePersons && can_be_a_save(&from),
            false => written(&from) > written(&place),
        };
        if !is_the_one {
            return self.beside(here, to);
        }
        // Between these two steps the new version has none by this name, and gets it next time.
        let aside =
            self.free_name(here, to, if nobodys { CAME } else { OLDER }).map(|aside| self.is.folder.join(aside));
        let Some(aside) = aside.filter(|aside| std::fs::rename(&place, aside).is_ok()) else {
            self.carried.left = true;
            return;
        };
        step();
        self.put(here, to);
        if !is_there(&place) {
            let _ = std::fs::rename(&aside, &place);
        } else if !nobodys {
            self.carried.beside.push(aside);
        }
    }

    /// Keep it beside what the new version has by its name.
    fn beside(&mut self, here: &Path, to: &Path) {
        let Some(aside) = self.free_name(here, to, OLDER) else {
            self.carried.left = true;
            return;
        };
        let place = self.is.folder.join(&aside);
        // (There already: copied from another disk, and cut short before it was deleted there.)
        if !is_there(&place) {
            self.put(here, &aside);
        }
        if is_there(&place) {
            self.carried.beside.push(place);
        }
    }

    /// The first name like "save.dat (older)", "save.dat (older 2)" that nothing in the new
    /// version has, or that the very same file has.
    fn free_name(&self, here: &Path, to: &Path, behind: &str) -> Option<PathBuf> {
        let own = to.file_name()?;
        (1..1000).find_map(|number: u32| {
            let mut name = own.to_os_string();
            name.push(match number {
                1 => format!(" ({behind})"),
                _ => format!(" ({behind} {number})"),
            });
            let aside = to.with_file_name(name);
            let place = self.is.folder.join(&aside);
            let free = !is_there(&place) || behind == OLDER && is_same(&self.was.folder.join(here), &place);
            free.then_some(aside)
        })
    }

    fn put(&mut self, here: &Path, to: &Path) {
        self.carried.left |= !move_over(&self.was.folder.join(here), &self.is.folder.join(to));
        self.moved.insert(to.to_path_buf());
    }

    fn is_moved(&self, inside: &Path) -> bool {
        inside.ancestors().any(|part| self.moved.contains(part))
    }
}

fn came_with(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    name.rsplit_once(" (").is_some_and(|(_, behind)| behind.starts_with(CAME))
}

/// Is a file the person's own version of one the game brings, to be read by the new version
/// too? Not a program, and nothing very large: that is a game that changed itself, and parts
/// of two versions do not go together.
fn can_be_a_save(file: &Path) -> bool {
    let Ok(there) = std::fs::metadata(file) else { return true };
    let mut start = Vec::new();
    let read = std::fs::File::open(file).and_then(|file| file.take(4).read_to_end(&mut start));
    let is_program = start == *b"\x7fELF" || start.starts_with(b"MZ") || start.starts_with(b"#!");
    there.is_dir() || there.len() <= LARGEST_SAVE && (read.is_err() || !is_program)
}

fn written(path: &Path) -> Option<SystemTime> {
    std::fs::symlink_metadata(path).ok()?.modified().ok()
}

/// Are these two files the same, byte for byte, or two links to one place? (Where one cannot be
/// read they are not known to be.)
fn is_same(one: &Path, other: &Path) -> bool {
    let link = |path: &Path| std::fs::read_link(path).ok();
    let size =
        |path: &Path| std::fs::symlink_metadata(path).ok().filter(|there| there.is_file()).map(|there| there.len());
    match (size(one), size(other)) {
        (Some(size), Some(others)) if size == others => {}
        (None, None) => return link(one).is_some() && link(one) == link(other),
        _ => return false,
    }
    let (Ok(one), Ok(other)) = (std::fs::File::open(one), std::fs::File::open(other)) else { return false };
    let mut both = [one, other].map(|file| std::io::BufReader::with_capacity(256 * 1024, file).bytes());
    loop {
        match both.each_mut().map(Iterator::next) {
            [None, None] => return true,
            [Some(Ok(one)), Some(Ok(other))] if one == other => {}
            _ => return false,
        }
    }
}

/// Move a file, a link or a folder to where nothing is. Between two disks (a game's folder, or
/// one in it, can be a link to one) that is copying it and then deleting it. What could not be
/// moved is where it was. Says whether all of it was.
fn move_over(from: &Path, to: &Path) -> bool {
    step();
    if rename_on_one_disk(from, to).is_ok() {
        return true;
    }
    let Ok(there) = std::fs::symlink_metadata(from) else { return false };
    if there.is_dir() {
        let entries = std::fs::read_dir(from).and_then(|all| all.collect::<Result<Vec<_>, _>>());
        let (Ok(entries), Ok(())) = (entries, std::fs::create_dir(to)) else { return false };
        let mut all = true;
        for entry in entries {
            all &= move_over(&entry.path(), &to.join(entry.file_name()));
        }
        let _ = std::fs::remove_dir(from);
        return all;
    }
    let copied = match there.is_file() {
        true => copy_whole(from, &there, to),
        false => copy_link(from, to),
    };
    step();
    if copied.is_ok() {
        // (Where it cannot be deleted, it is there twice, and nothing is lost.)
        let _ = std::fs::remove_file(from);
    }
    copied.is_ok()
}

/// Copy a file so that by its name there is all of it or nothing.
fn copy_whole(from: &Path, there: &std::fs::Metadata, to: &Path) -> std::io::Result<()> {
    let coming = to.with_file_name(COMING);
    let copied = (|| {
        let mut copy = std::fs::File::create(&coming)?;
        std::io::copy(&mut std::fs::File::open(from)?, &mut copy)?;
        // Which of two is the newest is told by this.
        if let Ok(at) = there.modified() {
            copy.set_modified(at)?;
        }
        // On the disk before the one it is a copy of is deleted.
        copy.sync_all()?;
        drop(copy);
        step();
        std::fs::set_permissions(&coming, there.permissions())?;
        std::fs::rename(&coming, to)
    })();
    if copied.is_err() {
        let _ = std::fs::remove_file(&coming);
    }
    copied
}

#[cfg(unix)]
fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::read_link(from) {
        Ok(target) => std::os::unix::fs::symlink(target, to),
        // (Something two programs talk through while they run: it holds nothing.)
        Err(_) => Ok(()),
    }
}

#[cfg(not(unix))]
fn copy_link(_from: &Path, _to: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Between any two things done to the person's files: where a test cuts them short, and says
/// that the two folders are on two disks.
#[cfg(not(test))]
pub(super) fn step() {}

#[cfg(not(test))]
use std::fs::rename as rename_on_one_disk;

#[cfg(test)]
pub(super) use tests::{rename_on_one_disk, step};

#[cfg(test)]
mod tests;
