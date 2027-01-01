//! What the person has in a game's folder (saved games, settings a game keeps beside itself),
//! moved into the folder of the version that takes its place.
//!
//! A game mostly looks for these beside the program that starts it, and from one version to the
//! next that program may lie somewhere else: in a folder called after the version
//! ("Glasswing-1.0"), in no folder at all, one folder deeper. So the program's old folder is
//! paired with its new one, the folders around them with each other, and what lay in the one is
//! moved into the other. A folder or a file that the new version still brings where it was stays
//! there: that is where the game reads it.
//!
//! **Whose a file is.** A game brings files of its own, and the person plays into some of them:
//! an empty `save.dat`, a `config.ini`. So what a game brought is written down when it is
//! unpacked, in its folder (see `Brought`). A file that is still as a version brought it is the
//! game's, and the new version's takes its place. Every other one is the person's and is kept,
//! whatever the new version brings.
//!
//! **Two of the same name** are both kept, one under the name the game reads and the other
//! beside it: "save.dat (older)", or "save.dat (came with the game)" for the game's own. Which
//! one the game reads:
//!
//! - what starts the game, what it says of itself and every program: always the new version's;
//! - otherwise the person's, where it is known to be theirs; of two of theirs the newest;
//! - never an empty one where the other has something in it.
//!
//! **Where it is not known** whose a file is, both are kept, the new version's is read, and the
//! person is told. That is so for a game that Crumpet Fetch 0.14 or before unpacked, or updated
//! since, and whose installer is gone (see `write_down`): each file that is another in the new
//! version is then there twice. When it was written says nothing for sure, since a folder that
//! was copied has other times.
//!
//! **Cut short anywhere** (the power goes, the program is killed), everything is in the old
//! folder or in the new one, and doing it again brings the rest. Nothing is deleted before what
//! takes its place is on the disk: between two disks a file is copied whole, written through
//! with its name, and only then deleted.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The list of what a game brought, in the game's folder: it goes where the folder goes. While
/// it is written it has more behind its name.
pub(super) const LIST: &str = ".crumpet-files"; // (not shown)
const LIST_COMING: &str = ".crumpet-files.coming"; // (not shown)

/// How the name of a file begins that is being copied from another disk, until all of it is
/// there.
const COMING: &str = ".crumpet-coming"; // (not shown)

/// What is put behind the name of the one of two that the game does not read.
const OLDER: &str = "older"; // (not shown)
const CAME: &str = "came with the game"; // (not shown)

/// What a game from GOG says of itself: its name and its version.
pub(super) const GAME_INFO: &str = "gameinfo"; // (not shown)

/// What starts a game, and what it says of itself: these are always the game's own.
const GAMES_OWN: [&str; 2] = [START, GAME_INFO]; // (not shown)
const START: &str = "start.sh"; // (not shown)

/// What starts the game while what the person saved is not in its folder yet: see
/// `hold_the_start`.
const START_HELD: &str = ".crumpet-start"; // (not shown)
const START_COMING: &str = ".crumpet-start-coming"; // (not shown)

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
    macs(name) || [LIST, LIST_COMING].contains(&name) || name.starts_with(COMING)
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
    /// `None` for one that was there already when the first list was made, and of which nobody
    /// can say whether the game brought it.
    sum: Option<u32>,
}

/// The files a game brought, in this version and in those before it, by their places in its
/// folder.
#[derive(Clone, Default)]
pub(super) struct Brought {
    files: HashMap<String, Vec<Came>>,
    /// The size and the sum of each by its name alone: a later version may lay its files out in
    /// another way, and what came with the game is still not the person's.
    named: HashMap<String, HashSet<(u64, u32)>>,
    /// Its links, and what each says of where it leads.
    links: HashSet<(String, String)>,
}

/// Is it one that a game brought?
#[derive(Clone, Copy, PartialEq)]
enum Known {
    Yes,
    /// It is as it was when the first list was made, and nobody could say then.
    NobodyKnows,
    No,
}

impl Brought {
    /// The file `inside` this folder was just written whole, and adds up to `sum` (a CRC-32, as
    /// in a zip).
    pub(super) fn add(&mut self, folder: &Path, inside: &Path, sum: u32) -> std::io::Result<()> {
        let there = std::fs::metadata(folder.join(inside))?;
        let came = Came { size: there.len(), written: nanoseconds(&there), sum: Some(sum) };
        self.put(place_in_list(inside), came);
        Ok(())
    }

    /// The same for a file that was not taken out of something: read once more for its sum.
    pub(super) fn add_read(&mut self, folder: &Path, inside: &Path) -> std::io::Result<()> {
        self.add(folder, inside, sum_of(&folder.join(inside))?)
    }

    /// The same for one that is not looked at: an installer says that it brings it.
    pub(super) fn add_said(&mut self, inside: &Path, size: u64, sum: u32) {
        self.put(place_in_list(inside), Came { size, written: 0, sum: Some(sum) });
    }

    pub(super) fn add_link(&mut self, inside: &Path, to: &str) {
        self.links.insert((place_in_list(inside), in_list(to)));
    }

    /// (Of two that are the same the first stays, with its time: put the newest first.)
    fn put(&mut self, place: String, came: Came) {
        if let Some(sum) = came.sum {
            let name = place.rsplit('/').next().unwrap_or_default().to_string();
            self.named.entry(name).or_default().insert((came.size, sum));
        }
        let here = self.files.entry(place).or_default();
        if !here.iter().any(|known| (known.size, known.sum) == (came.size, came.sum)) {
            here.push(came);
        }
    }

    /// And what others brought.
    pub(super) fn join(&mut self, others: Brought) {
        for (place, all) in others.files {
            all.into_iter().for_each(|came| self.put(place.clone(), came));
        }
        self.links.extend(others.links);
    }

    /// What is known of a game's folder, and whether that is everything: only then is each
    /// other file in it the person's.
    /// (`gogs`: is it a game of GOG's? Only such a one says its version in a file of that name.)
    fn of(folder: &Path, gogs: bool) -> (Brought, bool) {
        let Some(brought) = Brought::read(&folder.join(LIST)) else { return Default::default() };
        // A Crumpet from before there was a list takes it along into the version it installs,
        // of which the list then knows nothing.
        let info = Path::new(GAME_INFO);
        let is_of_this = !gogs || !brought.files.contains_key(GAME_INFO) || brought.has(folder, info) == Known::Yes;
        (brought, is_of_this)
    }

    /// (`None` where it is not one, or not all of it.)
    fn read(list: &Path) -> Option<Brought> {
        std::fs::symlink_metadata(list).ok().filter(|there| there.is_file())?;
        let mut lines = std::io::BufReader::new(std::fs::File::open(list).ok()?.take(LONGEST_LIST)).lines();
        let wanted: usize = lines.next()?.ok()?.strip_prefix("files ")?.parse().ok()?;
        let mut brought = Brought::default();
        let mut read = 0;
        for line in lines {
            let line = line.ok()?;
            let mut parts = line.splitn(4, ' ');
            let (size, written, sum, place) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
            read += 1;
            if size == "link" {
                let (long, both) = (written.parse().ok()?, place);
                let (place, to) = (both.get(..long)?, both.get(long..)?);
                brought.links.insert((place.to_string(), to.to_string()));
                continue;
            }
            let sum = match sum {
                "?" => None,
                sum => Some(u32::from_str_radix(sum, 16).ok()?),
            };
            brought.put(place.to_string(), Came { size: size.parse().ok()?, written: written.parse().ok()?, sum });
        }
        (read == wanted).then_some(brought)
    }

    /// Write the list into the game's folder. Whole or not at all: a game's changed files
    /// would be taken for the person's where half of it is missing.
    fn write(&self, folder: &Path) -> std::io::Result<()> {
        let (path, coming) = (folder.join(LIST), folder.join(LIST_COMING));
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
        let all = self.files.values().map(Vec::len).sum::<usize>() + self.links.len();
        writeln!(list, "files {all}")?; // (not shown)
        for (place, all) in &self.files {
            for Came { size, written, sum } in all {
                let sum = sum.map_or("?".to_string(), |sum| format!("{sum:08x}"));
                writeln!(list, "{size} {written} {sum} {place}")?;
            }
        }
        for (place, to) in &self.links {
            writeln!(list, "link {} - {place}{to}", place.len())?; // (not shown)
        }
        list.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(coming, path)
    }

    /// Write into the folder of a version that is not in its place yet what it brought, and
    /// what those before it did, the last of which is in `before`: a file that one of them
    /// brought and this one does not goes along, and is the game's still. One of which nobody
    /// knows whose it is goes along as that.
    pub(super) fn write_with(mut self, before: &Path, fresh: &Path, gogs: bool) -> std::io::Result<()> {
        self.add_links(fresh);
        let (known, is_all) = Brought::of(before, gogs);
        if !is_all {
            for (inside, came) in files_in(before) {
                if known.has(before, &inside) != Known::Yes && !is_there(&fresh.join(&inside)) {
                    self.put(place_in_list(&inside), came);
                }
            }
        }
        self.join(known);
        self.write(fresh)
    }

    /// Note the links that are in this folder, all of which the game brought.
    fn add_links(&mut self, folder: &Path) {
        each_in(folder, Path::new(""), &mut |inside, there| {
            if let (true, Ok(to)) = (there.is_symlink(), std::fs::read_link(folder.join(inside))) {
                self.add_link(inside, &to.to_string_lossy());
            }
        });
    }

    /// Say of the files in `laid`, which are about to be laid over a game, that they are not the
    /// person's. (Where it is not known what the game brought, that stays so: a list of these
    /// alone would make everything else theirs.)
    pub(super) fn join_list_of(mut self, laid: &Path, game: &Path) -> std::io::Result<()> {
        let (known, true) = Brought::of(game, true) else { return Ok(()) };
        self.add_links(laid);
        self.join(known);
        self.write(game)
    }

    /// Did a version bring this, or something in it?
    fn has_in(&self, inside: &Path) -> bool {
        let place = place_in_list(inside);
        self.files
            .keys()
            .any(|file| file.strip_prefix(&place).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
    }

    /// Is this the version in that folder, by what it says of itself?
    fn is_version_in(&self, folder: &Path) -> bool {
        self.files.contains_key(GAME_INFO) && self.has(folder, Path::new(GAME_INFO)) == Known::Yes
    }

    fn has(&self, folder: &Path, inside: &Path) -> Known {
        let file = folder.join(inside);
        let Ok(there) = std::fs::symlink_metadata(&file) else { return Known::No };
        let (place, written) = (place_in_list(inside), nanoseconds(&there));
        let mut here = self.files.get(&place).into_iter().flatten();
        // (With no time, as an installer says it or a lost clock leaves it, it has to be read.)
        let is_it =
            |came: &&Came| (came.size, came.written) == (there.len(), written) && (written != 0 || came.sum.is_none());
        match here.find(is_it) {
            Some(came) if came.sum.is_some() => Known::Yes,
            Some(_) => Known::NobodyKnows,
            // (A folder that was copied has other times.)
            None if self.has_read(&place, there.len(), &file).is_some() => Known::Yes,
            None => Known::No,
        }
    }

    /// What the file adds up to, where that is what a version brought to this place. By its name
    /// alone only where none brought anything there: a file of the game's that the person copied
    /// over another one of its files is their choice.
    fn has_read(&self, place: &str, size: u64, file: &Path) -> Option<u32> {
        let sums: Vec<u32> = match self.files.get(place) {
            Some(here) => here.iter().filter(|came| came.size == size).filter_map(|came| came.sum).collect(),
            None => {
                let named = self.named.get(place.rsplit('/').next()?)?;
                named.iter().filter(|(of, _)| *of == size).map(|(_, sum)| *sum).collect()
            }
        };
        // (Not read for nothing: it may be large.)
        if sums.is_empty() {
            return None;
        }
        sum_of(file).ok().filter(|sum| sums.contains(sum))
    }
}

/// Is it known of the game in this folder what it brought?
pub(super) fn is_written_down(folder: &Path) -> bool {
    !is_there(folder) || Brought::of(folder, true).1
}

/// Write down for a game that was unpacked before that was done what it brought, by what
/// installers say they bring: where one of them is of the very version that is there.
///
/// What none of them brings may be the person's, or left from a version whose installer is
/// gone: it is noted as not known.
pub(super) fn write_down(folder: &Path, installers: &[Brought]) -> std::io::Result<bool> {
    let Some(this) = installers.iter().find(|one| one.is_version_in(folder)) else { return Ok(false) };
    let mut said = Brought::of(folder, true).0;
    installers.iter().for_each(|one| said.join(one.clone()));
    let mut brought = Brought::default();
    for (inside, came) in files_in(folder) {
        let place = place_in_list(&inside);
        match said.has_read(&place, came.size, &folder.join(&inside)) {
            // (With the time it has here, it is not read again.)
            Some(sum) => brought.put(place, Came { sum: Some(sum), ..came }),
            _ if this.files.contains_key(&place) => {}
            _ => brought.put(place, came),
        }
    }
    brought.join(said);
    brought.write(folder)?;
    Ok(true)
}

/// Each thing in a folder that is no folder, by its place there. (No link is followed.)
fn each_in(folder: &Path, inside: &Path, found: &mut dyn FnMut(&Path, &std::fs::Metadata)) {
    for entry in std::fs::read_dir(folder.join(inside)).into_iter().flatten().flatten() {
        let Ok(there) = entry.metadata() else { continue };
        let here = inside.join(entry.file_name());
        match there.is_dir() {
            true => each_in(folder, &here, found),
            false => found(&here, &there),
        }
    }
}

/// Every file in a game's folder, but for the list.
fn files_in(folder: &Path) -> Vec<(PathBuf, Came)> {
    let mut files = Vec::new();
    each_in(folder, Path::new(""), &mut |inside, there| {
        if there.is_file() && !is_list(inside) {
            files.push((inside.to_path_buf(), Came { size: there.len(), written: nanoseconds(there), sum: None }));
        }
    });
    files
}

fn is_list(inside: &Path) -> bool {
    inside == Path::new(LIST) || inside == Path::new(LIST_COMING)
}

/// A file's place as it is in a list: without what was put behind a name where two had it.
fn place_in_list(inside: &Path) -> String {
    let parts = inside.iter().map(|part| {
        let part = part.to_string_lossy();
        in_list(part.rsplit_once(" (").filter(|(_, behind)| behind.starts_with(CAME)).map_or(&*part, |(own, _)| own))
    });
    parts.collect::<Vec<_>>().join("/")
}

/// (Each has a line.)
fn in_list(text: &str) -> String {
    text.replace(char::is_control, "\u{fffd}")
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

#[derive(Clone, Copy, PartialEq)]
enum Whose {
    TheGames,
    ThePersons,
    /// Nobody knows.
    Perhaps,
}

/// A version's folder, and what is known of the files that came with it: is that everything?
struct Version<'a> {
    folder: &'a Path,
    brought: Brought,
    is_all: bool,
    /// Is it a game of GOG's?
    gogs: bool,
}

impl Version<'_> {
    fn of(folder: &Path, gogs: bool) -> Version<'_> {
        let (brought, is_all) = Brought::of(folder, gogs);
        Version { folder, brought, is_all, gogs }
    }

    fn whose(&self, inside: &Path) -> Whose {
        let path = self.folder.join(inside);
        if is_link(&path) {
            let Ok(to) = std::fs::read_link(&path) else { return Whose::ThePersons };
            // A game's own links never lead out of it (see `gog::make_links`).
            if !super::gog::stays_inside(inside, &to) {
                return Whose::ThePersons;
            }
            let link = (place_in_list(inside), in_list(&to.to_string_lossy()));
            let is_known = self.brought.links.contains(&link) || !self.is_all;
            return if is_known { Whose::TheGames } else { Whose::Perhaps };
        }
        match self.brought.has(self.folder, inside) {
            Known::Yes => Whose::TheGames,
            Known::No if self.is_all => Whose::ThePersons,
            _ => Whose::Perhaps,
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

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|there| there.is_symlink())
}

/// (A link is never empty: what it leads to may not be there now.)
pub(super) fn is_empty(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|there| there.is_file() && there.len() == 0)
}

/// How it went.
#[derive(Default)]
pub(super) struct Carried {
    /// The old folder still holds something of the person's that could not be moved. Where it
    /// does not, all that is left there is what came with the game.
    pub left: bool,
    /// What was kept under another name since two had the same, by where it is now.
    pub beside: Vec<PathBuf>,
    /// The same for a program: the game has to use its own.
    pub parts: Vec<PathBuf>,
    /// What of the person's the game reads though it brought one too, which is beside it.
    pub used: Vec<PathBuf>,
}

/// Which program in a version's folder starts it, by its place there, where that is known. `None`
/// for a game of GOG's, which has `start.sh` at the top of every version, and so each of its
/// folders in the same place.
pub(super) type Starts<'a> = Option<&'a dyn Fn(&Path) -> Option<PathBuf>>;

/// A version's folder, and that program.
type Started<'a> = (&'a Path, Option<&'a Path>);

/// Move everything of the person's from the `old` version's folder into the `new` one's, which
/// is in its place. Links are moved as links, never followed.
pub(super) fn carry_over(old: Started, new: Started, gogs: bool) -> Carried {
    let (from, to) = match (starts_in(old), starts_in(new)) {
        _ if gogs => Default::default(),
        (Some(from), Some(to)) => (from, to),
        _ => by_their_only_folders(old.0, new.0),
    };
    let pairs = pairs(from, to);
    let (was, is) = (Version::of(old.0, gogs), Version::of(new.0, gogs));
    let mut moving = Moving { was, is, pairs: &pairs, moved: HashSet::new(), done: Carried::default() };
    moving.half_copied();
    let mut gone_through = None;
    for (from, to) in &pairs {
        moving.folder(from, to, gone_through);
        gone_through = Some(from.as_path());
    }
    moving.done
}

/// The folder its program is in, by its place in the game's. (Not through a link: what is
/// moved there, or from there, would not be in the game's folder.)
fn starts_in((folder, program): Started) -> Option<PathBuf> {
    let inside = program?.parent()?;
    let mut at = folder.to_path_buf();
    let real = inside.components().all(|part| {
        at.push(part);
        matches!(part, std::path::Component::Normal(_)) && is_folder(&at)
    });
    (real && folder.join(program?).is_file()).then(|| inside.to_path_buf())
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

/// Where in the new version something in the old one goes: into the folder that is paired with
/// the innermost one around it.
fn goes_to(inside: &Path, pairs: &[(PathBuf, PathBuf)]) -> PathBuf {
    let paired = pairs.iter().find_map(|(from, to)| Some(to.join(inside.strip_prefix(from).ok()?)));
    paired.unwrap_or_else(|| inside.to_path_buf())
}

struct Moving<'a> {
    was: Version<'a>,
    is: Version<'a>,
    /// The folders of the old version around its program, innermost first, each with the one of
    /// the new version that is in its place.
    pairs: &'a [(PathBuf, PathBuf)],
    /// What was moved into the new version, by its place there: no part of it.
    moved: HashSet<PathBuf>,
    done: Carried,
}

impl Moving<'_> {
    /// Copies that were cut short, in the folders they were made in. What each is a copy of is
    /// beside it, in one of the two versions. Where it is not, this may be all there is of it,
    /// and gets a name that can be seen.
    fn half_copied(&mut self) {
        let pairs = self.pairs;
        let mut copies = Vec::new();
        each_in(self.was.folder, Path::new(""), &mut |inside, there| {
            if there.is_file() && is_coming(inside) {
                copies.push(inside.to_path_buf());
            }
        });
        for inside in copies {
            let copy = self.was.folder.join(&inside);
            let beside = |version: &Version, inside: &Path| {
                let folder = version.folder.join(inside).parent().map(std::fs::read_dir);
                let mut others = folder.into_iter().flatten().flatten().flatten().map(|entry| entry.path());
                others.any(|other| !is_coming(&other) && begins_with(&other, &copy))
            };
            if is_empty(&copy) || beside(&self.was, &inside) || beside(&self.is, &goes_to(&inside, pairs)) {
                let _ = std::fs::remove_file(copy);
                continue;
            }
            let saved = (1..1000).map(|number| inside.with_file_name(format!("saved {number} ({OLDER})"))); // (not shown)
            let free = |saved: &PathBuf| {
                !is_there(&self.was.folder.join(saved)) && !is_there(&self.is.folder.join(goes_to(saved, pairs)))
            };
            match saved.into_iter().find(free) {
                Some(saved) if std::fs::rename(&copy, self.was.folder.join(&saved)).is_ok() => {
                    self.done.beside.push(self.is.folder.join(goes_to(&saved, pairs)));
                }
                _ => self.done.left = true,
            }
        }
    }

    /// Move what is in the folder `from` of the old version into `to` of the new one, but for
    /// the folder `done`, which was gone through before.
    fn folder(&mut self, from: &Path, to: &Path, done: Option<&Path>) {
        // (Read to its end before anything is taken out of it.)
        let entries = std::fs::read_dir(self.was.folder.join(from)).and_then(|all| all.collect::<Result<Vec<_>, _>>());
        let Ok(entries) = entries else {
            self.done.left = true;
            return;
        };
        for entry in entries {
            let name = entry.file_name();
            let here = from.join(&name);
            let is_macs = !self.was.gogs && from.as_os_str().is_empty() && macs(&name.to_string_lossy());
            if !is_macs && !is_list(&here) && done != Some(here.as_path()) {
                self.one(&here, &to.join(&name));
            }
        }
    }

    /// Where else than `to` the new version may have what is `here` in the old one: in a folder
    /// around the one its program is in now, or where it was in one of those around it before.
    fn other_places(&self, here: &Path, to: &Path) -> Vec<PathBuf> {
        let name = here.file_name().unwrap_or_default();
        let pair = self.pairs.iter().find(|(from, _)| here.parent() == Some(from));
        // Where it would be had the program not gone deeper.
        let stays = pair.map(|(from, to)| to.components().take(from.components().count()).collect::<PathBuf>());
        // Further up only where the game itself brought it there before, and so moved it: what it made
        // beside its program is looked for there again, whatever lies further up. Nor is it
        // another one that was further up before.
        let moved_it = pair.is_some() && self.was.brought.has_in(here);
        let was_there = |place: &Path| {
            let mut before = self.pairs.iter().filter_map(|(from, to)| Some(from.join(place.strip_prefix(to).ok()?)));
            before.any(|before| before != here && is_there(&self.was.folder.join(before)))
        };
        let around = to.ancestors().skip(2).filter(|_| moved_it).map(|folder| folder.join(name));
        let around = around.filter(|place| !was_there(place));
        let before = self.pairs.iter().filter_map(|(from, to)| Some(to.join(here.strip_prefix(from).ok()?)));
        stays.map(|folder| folder.join(name)).into_iter().chain(around).chain(before).collect()
    }

    /// What is `here` in the old version, and goes `to` there in the new one, or stays where the
    /// new one has it still.
    fn one(&mut self, here: &Path, to: &Path) {
        let there = |inside: &Path| std::fs::symlink_metadata(self.is.folder.join(inside)).ok().map(|it| it.is_dir());
        // What the new version has where this was, though its program went somewhere else: the
        // game reads the folder it brings. (Something moved before it is no part of it.)
        let mut places = self.other_places(here, to).into_iter().filter(|place| place != to && !self.is_moved(place));
        let brought = places.find_map(|place| there(&place).map(|is_folder| (place, is_folder)));
        match (is_folder(&self.was.folder.join(here)), there(to)) {
            (true, Some(true)) => self.folder(here, to, None),
            // What was put aside for the person's own, in the version before: this one has its own.
            (true, None) if came_with(here) && !self.was.holds_theirs(here) => {}
            (false, None) if came_with(here) && self.was.whose(here) == Whose::TheGames => {}
            (is_folder, None) => match brought {
                Some((place, true)) if is_folder => self.folder(here, &place, None),
                Some((place, false)) if !is_folder => self.either(here, &place),
                _ => self.put(here, to),
            },
            (false, Some(false)) => self.either(here, to),
            // A folder where the new version has a file, or the other way round.
            (true, Some(false)) if self.was.holds_theirs(here) => self.beside(here, to),
            (false, Some(true)) => self.instead_of_a_folder(here, to),
            _ => {}
        }
    }

    /// Both versions have a file (or a link) by this name: the old one's is `here`, and the new
    /// one's is at `to`.
    fn either(&mut self, here: &Path, to: &Path) {
        let (from, mut place) = (self.was.folder.join(here), self.is.folder.join(to));
        let held = self.is.folder.join(START_HELD);
        if to == Path::new(START) && is_there(&held) {
            place = held;
        }
        let was = self.was.whose(here);
        if was == Whose::TheGames || is_same(&from, &place) {
            return;
        }
        let is_the_new_ones = (self.is.gogs && always_the_games(to)) || is_program(&from) || is_program(&place);
        let (nothing_in_it, nothing_in_new) = (is_empty(&from), is_empty(&place));
        // (It has the version in it, so each has another, and nothing of the person's.)
        if self.is.gogs && was == Whose::Perhaps && here == Path::new(GAME_INFO) {
            return;
        }
        let brought = self.is.whose(to) == Whose::TheGames;
        let is_the_one = match (nothing_in_it, nothing_in_new) {
            _ if is_the_new_ones => false,
            (true, false) => false,
            (false, true) => true,
            _ if brought => was == Whose::ThePersons && can_be_a_save(&from),
            _ => written(&from) > written(&place),
        };
        match is_the_one {
            true => self.in_place_of(here, to, brought),
            false if is_the_new_ones => self.beside_as(here, to, true),
            false => self.beside(here, to),
        }
    }

    /// The person's file, or a link they made to where they keep their saves, where the new
    /// version has a folder. The link stays in use, but not in place of a part of the game: its
    /// folder may have been moved to another disk to make room, and is of the old version.
    fn instead_of_a_folder(&mut self, here: &Path, to: &Path) {
        match self.was.whose(here) {
            Whose::TheGames => {}
            Whose::ThePersons
                if is_link(&self.was.folder.join(here))
                    && !self.is.holds_theirs(to)
                    && is_small(&self.is.folder.join(to)) =>
            {
                self.in_place_of(here, to, true)
            }
            _ => self.beside(here, to),
        }
    }

    /// Put it where the game reads it, and what the new version has there beside it: that is
    /// what the version `brought`, or the person's too.
    fn in_place_of(&mut self, here: &Path, to: &Path, brought: bool) {
        let place = self.is.folder.join(to);
        // Between these two steps the new version has none by this name, and gets it next time.
        let Some(aside) = self.free_name(here, to, if brought { CAME } else { OLDER }) else {
            self.done.left = true;
            return;
        };
        let aside = self.is.folder.join(aside);
        if std::fs::rename(&place, &aside).is_err() {
            self.done.left = true;
            return;
        }
        step();
        self.put(here, to);
        if !is_there(&place) {
            let _ = std::fs::rename(&aside, &place);
        } else if brought {
            self.done.used.push(place);
        } else {
            self.done.beside.push(aside);
        }
    }

    /// Keep it beside what the new version has by its name.
    fn beside(&mut self, here: &Path, to: &Path) {
        self.beside_as(here, to, false);
    }

    /// Is it a `part` of the game, which it is no use to put in place of the new one?
    fn beside_as(&mut self, here: &Path, to: &Path, part: bool) {
        let Some(aside) = self.free_name(here, to, OLDER) else {
            self.done.left = true;
            return;
        };
        let place = self.is.folder.join(&aside);
        // (There already: copied from another disk, and cut short before it was deleted there.)
        if !is_there(&place) {
            self.put(here, &aside);
        }
        if is_there(&place) {
            if part { &mut self.done.parts } else { &mut self.done.beside }.push(place);
        }
    }

    /// The first name like "save.dat (older)", "save.dat (older 2)" that nothing in the new
    /// version has, or that the very same file has.
    fn free_name(&self, here: &Path, to: &Path, behind: &str) -> Option<PathBuf> {
        let own = to.file_name()?;
        (1..1000).find_map(|number: u32| {
            let aside = to.with_file_name(name_behind(own, behind, number));
            let place = self.is.folder.join(&aside);
            let free = !is_there(&place) || behind == OLDER && is_same(&self.was.folder.join(here), &place);
            free.then_some(aside)
        })
    }

    fn put(&mut self, here: &Path, to: &Path) {
        self.done.left |= !move_over(&self.was.folder.join(here), &self.is.folder.join(to));
        self.moved.insert(to.to_path_buf());
    }

    fn is_moved(&self, inside: &Path) -> bool {
        inside.ancestors().any(|part| self.moved.contains(part))
    }
}

/// What the person has in a game's folder, for extra content that is laid over the game.
pub(super) struct Theirs<'a>(Version<'a>);

impl<'a> Theirs<'a> {
    pub(super) fn of(game: &'a Path) -> Theirs<'a> {
        Theirs(Version::of(game, true))
    }

    pub(super) fn game(&self) -> &Path {
        self.0.folder
    }

    /// Give the file `there` another name if it is the person's and not the same as the `new`
    /// one that takes its place. That name, or `None` where it is no loss.
    pub(super) fn keep(&self, there: &Path, new: &Path) -> std::io::Result<Option<PathBuf>> {
        let (Some(folder), Some(name)) = (there.parent(), there.file_name()) else { return Ok(None) };
        // (Its own place: a folder of the game's can be a link to another one of it.)
        let inside = std::fs::canonicalize(folder)?;
        let inside = inside.strip_prefix(std::fs::canonicalize(self.game())?).unwrap_or(Path::new("")).join(name);
        if self.0.whose(&inside) == Whose::TheGames || is_empty(there) || is_same(there, new) {
            return Ok(None);
        }
        for number in 1..1000 {
            let place = there.with_file_name(name_behind(name, OLDER, number));
            if is_there(&place) && is_same(there, &place) {
                return Ok(None);
            }
            if !is_there(&place) {
                std::fs::rename(there, &place)?;
                step();
                return Ok(Some(place));
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    }
}

/// "save.dat (older)", "save.dat (older 2)".
fn name_behind(own: &OsStr, behind: &str, number: u32) -> OsString {
    let mut name = own.to_os_string();
    name.push(match number {
        1 => format!(" ({behind})"),
        _ => format!(" ({behind} {number})"),
    });
    name
}

/// What stands in for `start.sh` in a version that what the person saved is still being moved
/// into. Nobody has the turn at the game any more where that was cut short: it starts then, as
/// a game does that was never updated, and the next update brings the rest. It starts too where
/// nobody can say who has the turn.
const STAND_IN: &str = r#"#!/bin/sh
# Crumpet is moving what was saved into this version of the game, and holds the lock beside
# this folder until it has. What starts the game is .crumpet-start until then.
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd) || exit 1
# (The folder can be a link to another disk, and there can be a link to the folder.)
for game in "$here" "$(cd -- "$here" && pwd -P)"; do
    [ -e "$game.lock" ] || continue
    flock -n "$game.lock" true 2>/dev/null
    if [ $? -eq 1 ]; then
        echo "This game is being updated. Start it again in a moment." >&2 # (not shown)
        exit 1
    fi
done
exec "$here/.crumpet-start" "$@"
"#; // (not shown)

/// (Also one that another version of Crumpet worded: taken for the start itself, it would take
/// the place of that.)
fn is_stand_in(start: &Path) -> std::io::Result<bool> {
    Ok(String::from_utf8_lossy(&std::fs::read(start)?).contains(START_HELD))
}

/// Let nobody start the version in this folder until `let_it_start`. There is always something
/// that starts it, whenever this is cut short.
pub(super) fn hold_the_start(game: &Path) -> std::io::Result<()> {
    let (start, held, coming) = (game.join(START), game.join(START_HELD), game.join(START_COMING));
    let is_file = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|there| there.is_file());
    if !is_file(&start) || (is_file(&held) && is_stand_in(&start)?) {
        return Ok(());
    }
    let there = std::fs::metadata(&start)?;
    let put = |text: &[u8], to: &Path| {
        let _ = std::fs::remove_file(&coming);
        let mut file = std::fs::File::create_new(&coming)?;
        file.write_all(text)?;
        // (Who may start the game may start this.)
        file.set_permissions(there.permissions())?;
        file.set_modified(there.modified()?)?;
        file.sync_all()?;
        std::fs::rename(&coming, to)?;
        sync_names_beside(to)?;
        step();
        Ok::<(), std::io::Error>(())
    };
    put(&std::fs::read(&start)?, &held)?;
    put(STAND_IN.as_bytes(), &start)
}

/// Everything is in the game's folder: what starts it has its own name again.
pub(super) fn let_it_start(game: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_file(game.join(START_COMING));
    let held = game.join(START_HELD);
    if !std::fs::symlink_metadata(&held).is_ok_and(|there| there.is_file()) {
        return Ok(());
    }
    std::fs::rename(held, game.join(START))?;
    sync_names_beside(&game.join(START))
}

fn came_with(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    name.rsplit_once(" (").is_some_and(|(_, behind)| behind.starts_with(CAME))
}

/// The name the game knew it by, of one that was kept beside another.
pub(super) fn name_before(aside: &Path) -> String {
    let name = aside.file_name().unwrap_or_default().to_string_lossy();
    name.rsplit_once(" (").map_or(&*name, |(own, _)| own).to_string()
}

fn is_coming(file: &Path) -> bool {
    file.file_name().is_some_and(|name| name.to_string_lossy().starts_with(COMING))
}

fn always_the_games(inside: &Path) -> bool {
    GAMES_OWN.iter().any(|own| inside == Path::new(own))
}

/// (Where it cannot be read, it is not known to be one.)
fn is_program(file: &Path) -> bool {
    if !std::fs::metadata(file).is_ok_and(|there| there.is_file()) {
        return false;
    }
    let mut start = Vec::new();
    let read = std::fs::File::open(file).and_then(|file| file.take(4).read_to_end(&mut start));
    read.is_ok() && (start == *b"\x7fELF" || start.starts_with(b"MZ") || start.starts_with(b"#!"))
}

/// Is a file the person's own version of one the game brings, to be read by the new version
/// too? Not where it is very large: that is a game that changed itself, and parts of two
/// versions do not go together.
fn can_be_a_save(file: &Path) -> bool {
    std::fs::metadata(file).map_or(true, |there| there.is_dir() || there.len() <= LARGEST_SAVE)
}

/// Is there so little in this folder that it can only be a place for saves and settings? No
/// program, and nothing large.
fn is_small(folder: &Path) -> bool {
    let (mut whole, mut programs) = (0u64, false);
    each_in(folder, Path::new(""), &mut |inside, there| {
        whole = whole.saturating_add(there.len());
        programs = programs || is_program(&folder.join(inside));
    });
    whole <= LARGEST_SAVE && !programs
}

fn written(path: &Path) -> Option<SystemTime> {
    std::fs::symlink_metadata(path).ok()?.modified().ok()
}

/// Are these two files the same, byte for byte, or two links to one place? (Where one cannot be
/// read they are not known to be.)
fn is_same(one: &Path, other: &Path) -> bool {
    let link = |path: &Path| std::fs::read_link(path).ok();
    match (size_of(one), size_of(other)) {
        (Some(size), Some(others)) => size == others && begins_with(one, other),
        (None, None) => link(one).is_some() && link(one) == link(other),
        _ => false,
    }
}

/// (Of a file only, not of what a link leads to.)
fn size_of(path: &Path) -> Option<u64> {
    std::fs::symlink_metadata(path).ok().filter(|there| there.is_file()).map(|there| there.len())
}

/// Is all that is in the file `start` what the file `whole` begins with?
fn begins_with(whole: &Path, start: &Path) -> bool {
    if !matches!((size_of(whole), size_of(start)), (Some(size), Some(starts)) if starts <= size) {
        return false;
    }
    let (Ok(whole), Ok(start)) = (std::fs::File::open(whole), std::fs::File::open(start)) else { return false };
    let mut both = [whole, start].map(|file| std::io::BufReader::with_capacity(256 * 1024, file).bytes());
    loop {
        match both.each_mut().map(Iterator::next) {
            [_, None] => return true,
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
        if sync_names_beside(to).is_err() {
            return false;
        }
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
    // Its name too is on the disk before the one it is a copy of is deleted: the other disk may
    // write that down first, and then the power goes.
    let copied = copied.and_then(|()| sync_names_beside(to));
    step();
    if copied.is_ok() {
        // (Where it cannot be deleted, it is there twice, and nothing is lost.)
        let _ = std::fs::remove_file(from);
    }
    copied.is_ok()
}

/// Copy a file so that by its name there is all of it or nothing.
fn copy_whole(from: &Path, there: &std::fs::Metadata, to: &Path) -> std::io::Result<()> {
    // (Never over one that is there from before: see `Moving::half_copied`.)
    let named = |number: u32| to.with_file_name(if number == 0 { COMING.into() } else { format!("{COMING}-{number}") });
    let open = |coming: PathBuf| Some((std::fs::File::create_new(&coming).ok()?, coming));
    let (mut copy, coming) = match (0..100).map(named).find_map(open) {
        Some(opened) => opened,
        None => (std::fs::File::create_new(named(100))?, named(100)),
    };
    let copied = (|| {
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

/// Wait until what is by which name in the folder of `path` is on the disk.
pub(super) fn sync_names_beside(path: &Path) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(path);
    synced(folder);
    // (Windows has no such thing for a folder.)
    if cfg!(not(unix)) {
        return Ok(());
    }
    match std::fs::File::open(folder)?.sync_all() {
        // Some network disks do not know it either.
        Err(e) if matches!(e.kind(), std::io::ErrorKind::InvalidInput | std::io::ErrorKind::Unsupported) => Ok(()),
        done => done,
    }
}

/// Wait until everything in a folder is on the disk. A file that was just written is not for
/// half a minute, and is empty after a power cut. What a full disk only says then is said here.
pub(super) fn sync_all_in(folder: &Path) -> std::io::Result<()> {
    synced(folder);
    // At once for all that is on that disk: a game can be a hundred thousand files.
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let folder = std::fs::File::open(folder)?;
        // SAFETY: a call that takes only a file that is open, which `folder` is until after it.
        match unsafe { libc::syncfs(folder.as_raw_fd()) } {
            0 => Ok(()),
            _ => Err(std::io::Error::last_os_error()),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut done = Ok(());
        each_in(folder, Path::new(""), &mut |inside, there| {
            if there.is_file() && done.is_ok() {
                // (Windows wants it open for writing.)
                let file = std::fs::File::options().read(true).write(cfg!(windows)).open(folder.join(inside));
                // (One that nobody may write to cannot be waited for there.)
                done = file.map_or(Ok(()), |file| file.sync_all());
            }
        });
        done
    }
}

/// Between any two things done to the person's files: where a test cuts them short, and says
/// that the two folders are on two disks.
#[cfg(not(test))]
pub(super) fn step() {}

/// A test hears of what is waited for.
#[cfg(not(test))]
fn synced(_folder: &Path) {}

#[cfg(not(test))]
use std::fs::rename as rename_on_one_disk;

#[cfg(test)]
pub(super) use tests::{rename_on_one_disk, step, synced};

#[cfg(test)]
pub(super) mod tests;
