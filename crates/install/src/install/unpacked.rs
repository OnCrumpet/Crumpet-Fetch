//! Programs their makers publish as a plain archive for Linux (`.tar.gz`, `.tar.xz`,
//! `.zip`…) or as one bare file: unpacked into a folder of their own, put among the
//! person's apps, updated and removed like anything else.
//!
//! Each has its folder in the Applications folder, named after its id:
//!
//! ```text
//! ~/Applications/Unpacked/github-lumen-labs-lumen-0a1b2c3d4e/
//!   run             what starts it, the same in every version
//!   app/            what was in the archive
//!   came-with.json  which files that was, and what the menu shows of it
//! ```
//!
//! An archive says nothing of which file in it is the program: that is worked out here
//! from the names, from a menu entry that came with it, and from the files themselves
//! (see `choose`). Where nothing can be made out, nothing is guessed at: the archive
//! is kept in the downloads folder and the person is told.
//!
//! Many such programs save their settings beside themselves. So an update moves across
//! what the archive did not bring, and what was changed since (see `carry_over`).

use crate::winrun::{as_folder, short_sum};
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::library::InstalledApp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

mod streams;

pub(super) const FOLDER: &str = "Unpacked"; // (not shown)
pub(super) const RUN: &str = "run"; // (not shown)
const CAME_WITH: &str = "came-with.json"; // (not shown)
/// The same of the version before, while its files are being moved.
const BEFORE_WITH: &str = ".before-with"; // (not shown)

/// The most an archive may unpack to, and the most files it may hold: a small one can
/// hold a file of zeros that fills the disk.
const MOST_BYTES: u64 = 100 * 1024 * 1024 * 1024;
const MOST_FILES: usize = 500_000;

/// What was in the archive, kept beside it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct CameWith {
    /// Each file, by its place in `app/`.
    files: BTreeMap<String, Known>,
    /// Each link, the same way.
    #[serde(default)]
    links: Vec<String>,
    /// The program, by its place in `app/`.
    program: String,
    /// It is used in a terminal, and has no window of its own.
    #[serde(default)]
    terminal: bool,
    #[serde(default)]
    menu: Menu,
    /// The command it was given in `~/.local/bin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    command: Option<PathBuf>,
}

/// A file as it came: enough to tell whether it was changed since.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Known {
    bytes: u64,
    sum: u32,
    /// When it was last written, as it was put here (nanoseconds since 1970).
    at: u64,
}

/// What a menu entry that came with the program says, for the store's own entry of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Menu {
    /// Its picture, by its place in `app/`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    icon: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub categories: String,
    /// What its window is called, so that the desktop knows the window is this app's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub window: String,
}

/// What came of unpacking one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Unpacked {
    /// It is in its folder, and this starts it.
    Ready(PathBuf),
    /// All there was in it is an AppImage, for this to be put in place as any other.
    AppImage(PathBuf),
    /// There is no program in it that could be made out.
    NoProgram,
}

/// The folder an app is unpacked into. Named after its id, which no other app has.
fn folder_for(dirs: &Dirs, id: &str) -> PathBuf {
    let id = id.to_ascii_lowercase();
    dirs.applications.join(FOLDER).join(format!("{}-{}", as_folder(&id, 60), short_sum(&id)))
}

/// The folder for this install of the app `id`: the one its entry in the library is
/// started from, where it is unpacked already, whatever the app was called then.
pub(super) fn folder_for_app(dirs: &Dirs, id: &str, here: Option<&InstalledApp>) -> PathBuf {
    let has = here
        .filter(|entry| entry.store_managed)
        .and_then(|entry| folder_of(dirs, Path::new(entry.path.as_deref()?)))
        .filter(|folder| folder.is_dir());
    has.unwrap_or_else(|| folder_for(dirs, id))
}

/// Is this path what starts a program unpacked here, wherever the Applications folder
/// is? (See [`folder_of`], which knows where.)
pub fn is_launcher(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == RUN)
        && path.ancestors().nth(2).and_then(Path::file_name).is_some_and(|name| name == FOLDER)
}

/// Is this file what starts a program that was unpacked here? Then its folder.
pub fn folder_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    (is_launcher(program) && folder.parent()? == dirs.applications.join(FOLDER)).then(|| folder.to_path_buf())
}

/// What starts the app `id`, where it is unpacked here.
pub(super) fn launcher_of(dirs: &Dirs, id: &str) -> PathBuf {
    folder_for(dirs, id).join(RUN)
}

fn came_with(folder: &Path) -> Option<CameWith> {
    serde_json::from_slice(&std::fs::read(folder.join(CAME_WITH)).ok()?).ok()
}

fn not_one(why: &str) -> Error {
    Error::Unsupported(format!("The archive could not be unpacked: {why}"))
}

/// Unpack `archive` into `folder`, in place of an earlier version, and say what starts
/// it. `names` are what the program may be called: the app's name, its project's, the
/// archive's own. Until the new version is whole and has a program in it, the earlier
/// one is left as it is.
pub(super) fn install(
    dirs: &Dirs,
    archive: &Path,
    folder: &Path,
    names: &[&str],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Unpacked> {
    let fresh = folder.join("new"); // (not shown)
    let had_folder = folder.is_dir();
    let done = (|| {
        put_back(folder)?;
        let _ = std::fs::remove_dir_all(&fresh);
        std::fs::create_dir_all(&fresh)?;
        let mut into = Into { top: fresh.clone(), files: BTreeMap::new(), links: Vec::new(), written: 0, progress };
        // (A bare file, or one that was only packed, is named after the archive.)
        let alone = names.last().map(|name| plain(name)).filter(|name| !name.is_empty());
        take_out(archive, alone.as_deref().unwrap_or("app"), &mut into)?;
        let Into { files, links, .. } = into;
        // Nearly every archive has one folder in it, named with the version, and
        // everything in there: left out, so that places stay the same from one version
        // to the next. (Links are not made yet, and count too.)
        let top = Some(only_folder(&fresh)).filter(|top| links.iter().all(|(at, _)| at.starts_with(top)));
        let top = top.unwrap_or_else(|| fresh.clone());
        let mut linked: Vec<String> = links
            .iter()
            .filter_map(|(at, _)| Some(at.strip_prefix(&top).ok()?.to_string_lossy().replace('\\', "/")))
            .collect();
        linked.sort();
        super::gog::make_links(&top, links)?;
        let mut files = under(&fresh, &top, files);
        let Some(chosen) = choose(&top, files.keys(), names) else { return Ok(Unpacked::NoProgram) };
        if chosen.appimage {
            let whole = fresh.join(".AppImage"); // (not shown)
            std::fs::rename(top.join(&chosen.program), &whole)?;
            return Ok(Unpacked::AppImage(whole));
        }
        may_run(&top.join(&chosen.program))?;
        let before = came_with(folder);
        let app = folder.join("app"); // (not shown)
        let old = folder.join("before"); // (not shown)
        for (place, known) in &mut files {
            known.at = written_at(&top.join(place));
        }
        let came = CameWith {
            files,
            links: linked,
            command: before.as_ref().and_then(|before| before.command.clone()),
            program: chosen.program,
            terminal: chosen.terminal,
            menu: chosen.menu,
        };
        // Written beside, and put in place with the app: what is in there and what is
        // said of it are never of two versions for longer than the two moves take.
        let (list, start) = (folder.join(".came-with"), folder.join(".run")); // (not shown)
        std::fs::write(&list, serde_json::to_vec(&came).map_err(|e| not_one(&e.to_string()))?)?;
        std::fs::write(&start, starter(&app.join(&came.program), came.terminal))?;
        may_run(&start)?;
        let had = app.is_dir();
        if had {
            // (What the earlier version came with, for the case that this is cut short.)
            let _ = std::fs::copy(folder.join(CAME_WITH), folder.join(BEFORE_WITH));
            std::fs::rename(&app, &old)?;
        }
        if let Err(e) = std::fs::rename(&top, &app) {
            if had {
                let _ = std::fs::rename(&old, &app);
            }
            return Err(e.into());
        }
        std::fs::rename(&list, folder.join(CAME_WITH))?;
        std::fs::rename(&start, folder.join(RUN))?;
        // Emptied only once everything of the person's is out of it.
        if had && carry_over(&old, &app, &before.unwrap_or_default(), &came) {
            let _ = std::fs::remove_dir_all(&old);
            let _ = std::fs::remove_file(folder.join(BEFORE_WITH));
        }
        give_command(dirs, folder, came);
        Ok(Unpacked::Ready(folder.join(RUN)))
    })();
    if !matches!(done, Ok(Unpacked::AppImage(_))) {
        let _ = std::fs::remove_dir_all(&fresh);
    }
    if !had_folder && !matches!(done, Ok(Unpacked::Ready(_)) | Ok(Unpacked::AppImage(_))) {
        let _ = std::fs::remove_dir_all(folder);
    }
    done
}

/// An update that was cut short (the power went) between its two moves left the
/// version before under its other name: put back first.
fn put_back(folder: &Path) -> Result<()> {
    let (app, old) = (folder.join("app"), folder.join("before")); // (not shown)
    if !old.is_dir() {
        return Ok(());
    }
    if !app.is_dir() {
        return Ok(std::fs::rename(&old, &app)?);
    }
    // Both are there: the new one is in place, and the person's files were still to
    // be moved. What it came with may still be waiting for its name.
    for (from, to) in [(".came-with", CAME_WITH), (".run", RUN)] {
        // (not shown)
        let _ = std::fs::rename(folder.join(from), folder.join(to));
    }
    let came = came_with(folder).unwrap_or_default();
    let before = std::fs::read(folder.join(BEFORE_WITH)).ok().and_then(|list| serde_json::from_slice(&list).ok());
    if !carry_over(&old, &app, &before.unwrap_or_default(), &came) {
        return Err(not_one(&format!("what an earlier update left in {} could not be moved", old.display())));
    }
    Ok(std::fs::remove_dir_all(&old)?)
}

/// Move what is the person's in `old` across to `new`. That is every file the archive
/// did not bring (saved games, settings a program keeps beside itself), and every one
/// it did bring that was changed since. Where the new version has a file by that name,
/// the changed one stays in its place only if the maker's has not changed either;
/// otherwise the maker's is used and the person's is kept beside it, as `name.yours`.
/// Says whether all of it was moved.
fn carry_over(old: &Path, new: &Path, before: &CameWith, now: &CameWith) -> bool {
    let mut all = true;
    // Folders still to look in: where each was, and where what is in it goes.
    let mut waiting = vec![(PathBuf::new(), PathBuf::new())];
    while let Some((inside, to_inside)) = waiting.pop() {
        let Ok(entries) = std::fs::read_dir(old.join(&inside)) else {
            all = false;
            continue;
        };
        for entry in entries {
            let Ok((entry, kind)) = entry.and_then(|entry| entry.file_type().map(|kind| (entry, kind))) else {
                all = false;
                continue;
            };
            let (place, to_place) = (inside.join(entry.file_name()), to_inside.join(entry.file_name()));
            let (from, to) = (old.join(&place), new.join(&to_place));
            let there = std::fs::symlink_metadata(&to).ok();
            if kind.is_dir() {
                // Where the new version has a file or a link by a folder's name, what is the
                // person's in there goes into a folder beside it. (Most often nothing is:
                // `lib64` is a folder in one version and a link to `lib` in the next.)
                let to = match &there {
                    Some(there) if !there.is_dir() => to_inside.join(beside(old, &inside, new, &to)),
                    _ => to_place,
                };
                waiting.push((place, to));
                continue;
            }
            let key = place.to_string_lossy().replace('\\', "/");
            let came = before.files.get(&key);
            // A link of the person's own (to a folder on another disk, say) is moved as
            // it is, never followed.
            if kind.is_symlink() {
                if before.links.contains(&key) {
                    continue;
                }
                all &= match there {
                    None => move_to(&from, &to),
                    // They moved something of the maker's elsewhere and left the link: it
                    // leads there still, where the maker has nothing new in its place.
                    Some(_) if is_as_before(&key, before, now) && is_as_it_came(new, &key, now) => {
                        take_away(&to) && move_to(&from, &to)
                    }
                    Some(_) => move_to(&from, &to.with_file_name(beside(old, &inside, new, &to))),
                };
                continue;
            }
            if came.is_some_and(|came| unchanged(&from, came)) {
                continue;
            }
            all &= match (there, now.files.get(&key)) {
                (None, _) => move_to(&from, &to),
                // The maker's own file is as it was: the person's changes go on.
                (Some(_), Some(new)) if came.is_some_and(|came| same(came, new)) && unchanged(&to, new) => {
                    move_to(&from, &to)
                }
                // A program that updated itself changed its own files: those are not the
                // person's, and the new version's are used.
                (Some(_), _) if is_program(&from) => true,
                (Some(_), _) => move_to(&from, &to.with_file_name(beside(old, &inside, new, &to))),
            };
        }
    }
    all
}

/// A name beside `to` for what is the person's: `settings.ini.yours`, or the next number
/// where an earlier update left one by that name (which may still be waiting in `old`).
fn beside(old: &Path, inside: &Path, new: &Path, to: &Path) -> String {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let folder = to.parent().unwrap_or(new);
    let is_free = |name: &String| {
        [&old.join(inside), folder].iter().all(|folder| std::fs::symlink_metadata(folder.join(name)).is_err())
    };
    let names = (1..).map(|n| if n == 1 { format!("{name}.yours") } else { format!("{name}.yours-{n}") });
    names.into_iter().find(is_free).unwrap_or_default()
}

/// Is everything the new version brought at this place, a file or a folder of them, what
/// the version before brought there too?
fn is_as_before(key: &str, before: &CameWith, now: &CameWith) -> bool {
    let folder = format!("{key}/");
    let brought = now.files.iter().filter(|(file, _)| *file == key || file.starts_with(&folder));
    let was_there = |(file, new): (&String, &Known)| before.files.get(file).is_some_and(|came| same(came, new));
    brought.into_iter().all(was_there) && !now.links.iter().any(|link| link == key || link.starts_with(&folder))
}

fn same(one: &Known, other: &Known) -> bool {
    (one.bytes, one.sum) == (other.bytes, other.sum)
}

/// Is there nothing at this place in `new` but what the archive put there? An update that
/// was cut short is finished only by the next one, and the app was used in between.
fn is_as_it_came(new: &Path, key: &str, now: &CameWith) -> bool {
    let mut waiting = vec![key.to_string()];
    while let Some(key) = waiting.pop() {
        let place = new.join(&key);
        let Ok(there) = std::fs::symlink_metadata(&place) else { return false };
        if !there.is_dir() {
            if !there.is_file() || !now.files.get(&key).is_some_and(|came| unchanged(&place, came)) {
                return false;
            }
            continue;
        }
        let Ok(inside) = std::fs::read_dir(&place).and_then(|inside| inside.collect::<std::io::Result<Vec<_>>>())
        else {
            return false;
        };
        waiting.extend(inside.iter().map(|entry| format!("{key}/{}", entry.file_name().to_string_lossy())));
    }
    true
}

fn take_away(place: &Path) -> bool {
    match std::fs::symlink_metadata(place) {
        Ok(there) if there.is_dir() => std::fs::remove_dir_all(place).is_ok(),
        _ => std::fs::remove_file(place).is_ok(),
    }
}

fn move_to(from: &Path, to: &Path) -> bool {
    to.parent().is_some_and(|parent| std::fs::create_dir_all(parent).is_ok()) && std::fs::rename(from, to).is_ok()
}

/// Is this file still as the archive brought it? By its size and when it was written;
/// where only the second differs (a copy, a backup put back), by what is in it.
fn unchanged(file: &Path, came: &Known) -> bool {
    let Ok(meta) = std::fs::metadata(file) else { return false };
    meta.len() == came.bytes && (written_at(file) == came.at || sum_of(file) == Some(came.sum))
}

fn written_at(file: &Path) -> u64 {
    let at = std::fs::metadata(file).and_then(|meta| meta.modified()).ok();
    at.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |at| at.as_nanos() as u64)
}

fn sum_of(file: &Path) -> Option<u32> {
    let mut sum = flate2::Crc::new();
    let mut file = std::fs::File::open(file).ok()?;
    let mut piece = vec![0u8; 1 << 16];
    loop {
        match file.read(&mut piece).ok()? {
            0 => return Some(sum.sum()),
            read => sum.update(&piece[..read]),
        }
    }
}

/// The one folder in `fresh`, where that is all there is in it (and so on down).
fn only_folder(fresh: &Path) -> PathBuf {
    let mut top = fresh.to_path_buf();
    for _ in 0..8 {
        let mut inside = std::fs::read_dir(&top).into_iter().flatten().flatten();
        match (inside.next(), inside.next()) {
            (Some(one), None) if one.file_type().is_ok_and(|kind| kind.is_dir()) => top = one.path(),
            _ => break,
        }
    }
    top
}

/// The files, by their place from `top` on. (All are in there: see [`only_folder`].)
fn under(fresh: &Path, top: &Path, files: BTreeMap<PathBuf, Known>) -> BTreeMap<String, Known> {
    let above = top.strip_prefix(fresh).unwrap_or(Path::new(""));
    let place = |file: &Path| Some(file.strip_prefix(above).ok()?.to_string_lossy().replace('\\', "/"));
    files.into_iter().filter_map(|(file, known)| Some((place(&file)?, known))).collect()
}

/// Where an archive is being unpacked to.
struct Into<'a> {
    top: PathBuf,
    files: BTreeMap<PathBuf, Known>,
    /// Made last, once every file is in its place (see `gog::make_links`).
    links: Vec<(PathBuf, String)>,
    written: u64,
    progress: &'a mut dyn FnMut(u64, Option<u64>) -> bool,
}

impl Into<'_> {
    /// Write one file, at a place inside the folder.
    fn file(&mut self, place: &Path, from: &mut dyn Read, runs: bool) -> Result<()> {
        use std::io::Write;
        if self.files.len() >= MOST_FILES {
            return Err(not_one("it holds too many files"));
        }
        let to = self.top.join(place);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // No link is made before every file is written, so this cannot be one that
        // leads out of the folder.
        let mut out = std::fs::File::create(&to)?;
        let (mut sum, mut bytes) = (flate2::Crc::new(), 0u64);
        let mut piece = vec![0u8; 256 * 1024];
        loop {
            let read = from.read(&mut piece).map_err(|e| not_one(&e.to_string()))?;
            if read == 0 {
                break;
            }
            self.written += read as u64;
            if self.written > MOST_BYTES {
                return Err(not_one("it is far too large"));
            }
            out.write_all(&piece[..read])?;
            sum.update(&piece[..read]);
            bytes += read as u64;
            if !(self.progress)(self.written, None) {
                return Err(Error::Cancelled);
            }
        }
        drop(out);
        if runs {
            may_run(&to)?;
        }
        self.files.insert(place.to_path_buf(), Known { bytes, sum: sum.sum(), at: 0 });
        Ok(())
    }
}

#[cfg(unix)]
fn may_run(file: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    Ok(std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))?)
}

#[cfg(not(unix))]
fn may_run(_: &Path) -> Result<()> {
    Ok(())
}

/// A name in an archive as a place inside a folder: `None` for one that leads
/// elsewhere (it is absolute, or climbs out).
fn inside(name: &Path) -> Option<PathBuf> {
    let mut place = PathBuf::new();
    for part in name.components() {
        match part {
            Component::Normal(part) => place.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!place.as_os_str().is_empty()).then_some(place)
}

/// Take everything out of `archive`. What it is packed with is told by its first bytes,
/// not its name. One that turns out to be a single file is put there as `alone`.
fn take_out(archive: &Path, alone: &str, into: &mut Into) -> Result<()> {
    let open = || std::fs::File::open(archive).map(std::io::BufReader::new);
    let mut start = [0u8; 6];
    let read = open()?.read(&mut start)?;
    let start = &start[..read];
    if start.starts_with(b"PK\x03\x04") {
        return take_out_of_zip(archive, into);
    }
    let unpacked: Box<dyn Read> = match start {
        [0x1f, 0x8b, ..] => Box::new(flate2::read::MultiGzDecoder::new(open()?)),
        [0xfd, b'7', b'z', b'X', b'Z', 0] => Box::new(lzma_rust2::XzReader::new(open()?, true)),
        [b'B', b'Z', b'h', ..] => Box::new(bzip2::read::MultiBzDecoder::new(open()?)),
        // (Or a frame to be passed over first, as `pzstd` writes.)
        [0x28, 0xb5, 0x2f, 0xfd, ..] | [0x50..=0x5f, 0x2a, 0x4d, 0x18, ..] => Box::new(streams::Zst::new(open()?)),
        [b'7', b'z', 0xbc, 0xaf, ..] => return Err(not_one("it is a 7z archive")),
        _ => Box::new(open()?),
    };
    let mut unpacked = std::io::BufReader::with_capacity(1 << 16, unpacked);
    // A tar says so 257 bytes in; anything else is one file.
    let mut head = Vec::new();
    unpacked.by_ref().take(512).read_to_end(&mut head).map_err(|e| not_one(&e.to_string()))?;
    let is_tar = head.get(257..262) == Some(b"ustar");
    let mut whole = std::io::Cursor::new(head).chain(unpacked);
    if !is_tar {
        return into.file(Path::new(alone), &mut whole, true);
    }
    take_out_of_tar(whole, into)
}

fn take_out_of_tar(tar: impl Read, into: &mut Into) -> Result<()> {
    use tar::EntryType;
    let broken = |e: std::io::Error| not_one(&e.to_string());
    let mut archive = tar::Archive::new(tar);
    for entry in archive.entries().map_err(broken)? {
        let mut entry = entry.map_err(broken)?;
        let Some(place) = entry.path().ok().and_then(|name| inside(&name)) else { continue };
        let runs = entry.header().mode().is_ok_and(|mode| mode & 0o111 != 0);
        match entry.header().entry_type() {
            EntryType::Regular | EntryType::Continuous | EntryType::GNUSparse => into.file(&place, &mut entry, runs)?,
            EntryType::Directory => std::fs::create_dir_all(into.top.join(&place))?,
            EntryType::Symlink => {
                let to = entry.link_name().ok().flatten().map(|to| to.to_string_lossy().into_owned());
                if let Some(to) = to.filter(|_| into.links.len() < super::gog::MOST_LINKS) {
                    into.links.push((into.top.join(&place), to));
                }
            }
            // The same file by a second name: a copy of it, as it is inside already.
            EntryType::Link => {
                let first = entry.link_name().ok().flatten().and_then(|to| inside(&to));
                let Some(first) = first.filter(|first| into.files.contains_key(first)) else { continue };
                let mut from = std::fs::File::open(into.top.join(&first))?;
                into.file(&place, &mut from, runs)?;
            }
            // Devices, pipes and the like are never made.
            _ => {}
        }
    }
    Ok(())
}

fn take_out_of_zip(archive: &Path, into: &mut Into) -> Result<()> {
    let broken = |e: zip::result::ZipError| not_one(&e.to_string());
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?).map_err(broken)?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(broken)?;
        let Some(place) = entry.enclosed_name().and_then(|name| inside(&name)) else { continue };
        let mode = entry.unix_mode();
        if entry.is_dir() {
            std::fs::create_dir_all(into.top.join(&place))?;
        } else if mode.is_some_and(|mode| mode & 0o170000 == 0o120000) {
            let mut to = String::new();
            entry.by_ref().take(4096).read_to_string(&mut to).map_err(|e| not_one(&e.to_string()))?;
            if into.links.len() < super::gog::MOST_LINKS {
                into.links.push((into.top.join(&place), to));
            }
        } else {
            into.file(&place, &mut entry, mode.is_some_and(|mode| mode & 0o111 != 0))?;
        }
    }
    Ok(())
}

/// An archive's name without what says how it is packed.
pub(super) fn without_ending(name: &str) -> &str {
    const ENDINGS: [&str; 13] = [
        ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tgz", ".txz", ".tbz", ".tar", ".zip", ".gz", ".xz", ".zst",
        ".bz2",
    ]; // (not shown)
    let lower = name.to_ascii_lowercase();
    let ending = ENDINGS.iter().find(|ending| lower.ends_with(*ending) && lower.len() > ending.len());
    ending.map_or(name, |ending| &name[..name.len() - ending.len()])
}

/// Take away what unpacking left in `folder`, and the folder where nothing else is in it.
pub(super) fn clear_work(folder: &Path) {
    let _ = std::fs::remove_dir_all(folder.join("new")); // (not shown)
    let _ = std::fs::remove_dir(folder);
}

/// What a file is, to someone looking for the program among many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    AppImage,
    /// A program for this computer's processor.
    Program,
    /// One of 32 bits on a computer of 64: it may start there, or lack all it needs.
    Narrow,
    Script,
}

/// What this file is, where it is something that can be started here. A program for
/// another processor is not, and neither is a library.
fn kind_of(file: &Path) -> Option<Kind> {
    let mut start = Vec::new();
    std::fs::File::open(file).ok()?.take(4096).read_to_end(&mut start).ok()?;
    if start.starts_with(b"#!") {
        return Some(Kind::Script);
    }
    let name = file.file_name()?.to_string_lossy();
    if !start.starts_with(b"\x7fELF") || start.len() < 64 || name.ends_with(".so") || name.contains(".so.") {
        return None;
    }
    // (Every processor Linux runs on here keeps its numbers this way round.)
    let two = |at: usize| u16::from_le_bytes([start[at], start[at + 1]]);
    let (is_wide, sort, processor) = (start[4] == 2, two(16), two(18));
    let ours = match std::env::consts::ARCH {
        "x86_64" => processor == 62 || processor == 3,
        "aarch64" => processor == 183,
        "x86" => processor == 3,
        "arm" => processor == 40,
        "riscv64" => processor == 243 && is_wide,
        _ => true,
    };
    // (2: a program at a fixed place; 3: one that can be anywhere, as libraries are too.)
    if !ours || !matches!(sort, 2 | 3) {
        return None;
    }
    Some(match start.get(8..11) {
        Some(b"AI\x02") => Kind::AppImage,
        _ if processor == 3 && std::env::consts::ARCH == "x86_64" => Kind::Narrow,
        _ => Kind::Program,
    })
}

fn is_program(file: &Path) -> bool {
    let mut start = [0u8; 4];
    std::fs::File::open(file).and_then(|mut file| file.read_exact(&mut start)).is_ok() && &start == b"\x7fELF"
}

/// A program's name without its version, system and processor, in small letters:
/// "kubectl" for `kubectl-v1.30-linux-amd64`, "lumeneditor" for "Lumen Editor".
fn plain(name: &str) -> String {
    const NOT_NAMES: [&str; 28] = [
        "linux",
        "linux64",
        "linux32",
        "x86",
        "x64",
        "x32",
        "amd64",
        "i386",
        "i686",
        "aarch64",
        "arm64",
        "arm",
        "armv7",
        "armhf",
        "gnu",
        "musl",
        "glibc",
        "unknown",
        "portable",
        "release",
        "stable",
        "static",
        "bin",
        "tar",
        "zip",
        "standalone",
        "64bit",
        "gtk",
    ]; // (not shown)
    let lower = name.to_lowercase();
    let mut out = String::new();
    for word in lower.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()) {
        let number = word.trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit());
        if !out.is_empty() && (number || NOT_NAMES.contains(&word)) {
            break;
        }
        out.push_str(word);
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Chosen {
    program: String,
    appimage: bool,
    terminal: bool,
    menu: Menu,
}

/// Words that say a program is not the one to open, but something it uses.
const HELPERS: [&str; 22] = [
    "sandbox", "crash", "updat", "uninst", "unins", "helper", "handler", "install", "setup", "postinst", "xdg", "test",
    "bench", "example", "askpass", "daemon", "plugin", "wrapper", "ldlinux", "gdb", "debug", "report",
]; // (not shown)

/// Folders that hold what a program brings along for itself: another language's own
/// programs, libraries, pictures.
const NOT_HERE: [&str; 14] = [
    "lib",
    "lib64",
    "libexec",
    "node_modules",
    "jre",
    "jdk",
    "jbr",
    "runtime",
    "python",
    "plugins",
    "locales",
    "doc",
    "docs",
    "completions",
]; // (not shown)

/// Which of these files is the program, if that can be told. Its name goes first: the
/// one a menu entry in the archive starts, then the one called as the app is. A file
/// that is the only program there needs no name. Among several that are called
/// something else, none is picked: a wrong one would be opened as if it were the app.
fn choose<'a>(top: &Path, files: impl Iterator<Item = &'a String> + Clone, names: &[&str]) -> Option<Chosen> {
    let wanted: Vec<String> = names.iter().map(|name| plain(name)).filter(|name| name.len() > 1).collect();
    let entries: Vec<Entry> = files
        .clone()
        .filter(|file| file.ends_with(".desktop"))
        .filter_map(|file| Entry::read(&std::fs::read_to_string(top.join(file)).ok()?))
        .collect();
    let name_of = |file: &str| file.rsplit('/').next().unwrap_or(file).to_string();
    let mut found: Vec<(i32, usize, &String, Kind)> = Vec::new();
    for file in files.clone() {
        let name = name_of(file);
        let folders: Vec<&str> = file.split('/').rev().skip(1).collect();
        // (Only what is at hand is read: a large app is tens of thousands of files.)
        if folders.len() > 5 || name.ends_with(".desktop") {
            continue;
        }
        let Some(kind) = kind_of(&top.join(file)) else { continue };
        let stem = name.strip_suffix(".sh").unwrap_or(&name);
        let called = plain(stem);
        let is_named = wanted.contains(&called);
        let started = entries.iter().any(|entry| entry.program == name);
        let helps = |word: &&str| called.contains(*word) && !wanted.iter().any(|wanted| wanted.contains(*word));
        if !started && HELPERS.iter().any(helps) {
            continue;
        }
        let near = called.len() > 2
            && wanted.iter().any(|w| w.len() > 2 && (w.starts_with(&called) || called.starts_with(w.as_str())));
        let mut score = match kind {
            Kind::AppImage => 60,
            Kind::Program => 10,
            // (Never before one of 64 bits that is called the same: many games bring both.)
            Kind::Narrow => 0,
            Kind::Script => 0,
        };
        score += if started { 100 } else { 0 };
        score += if is_named {
            60
        } else if near {
            25
        } else {
            0
        };
        score -= 5 * folders.iter().filter(|folder| **folder != "bin" && **folder != "usr").count() as i32;
        score -= if folders.iter().any(|folder| NOT_HERE.contains(folder)) { 40 } else { 0 };
        found.push((score, folders.len(), file, kind));
    }
    // The only program there is.
    let is_one = |kind: &Kind| matches!(kind, Kind::Program | Kind::Narrow);
    let programs = found.iter().filter(|(score, _, _, kind)| is_one(kind) && *score > -20).count();
    for (score, _, _, kind) in &mut found {
        if programs == 1 && is_one(kind) {
            *score += 25;
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.len().cmp(&b.2.len())).then(a.2.cmp(b.2)));
    let (_, _, program, kind) = found.into_iter().find(|(score, ..)| *score >= 25)?;
    let name = name_of(program);
    let entry =
        entries.iter().find(|entry| entry.program == name).or_else(|| entries.iter().find(|_| entries.len() == 1));
    let has_window = || has_window(&top.join(program)) || files.clone().any(|file| name_of(file) == "icudtl.dat"); // (not shown)
    let terminal = match entry {
        Some(entry) => entry.terminal,
        // A script says nothing of itself: the programs beside it do.
        None if kind == Kind::Script => {
            let mut beside = files.clone().filter(|file| file.split('/').count() < 4).map(|file| top.join(file));
            !beside.any(|file| kind_of(&file).as_ref().is_some_and(is_one) && self::has_window(&file))
        }
        None => !has_window(),
    };
    let menu = Menu {
        icon: icon_among(files, entry.map(|entry| entry.icon.as_str()), &wanted).unwrap_or_default(),
        categories: entry.map(|entry| entry.categories.clone()).unwrap_or_default(),
        window: entry.map(|entry| entry.window.clone()).unwrap_or_default(),
    };
    Some(Chosen { program: program.clone(), appimage: kind == Kind::AppImage, terminal, menu })
}

/// Does this program open a window? By the names of what draws one on Linux, which are
/// in the file whether it is linked with them or looks for them as it starts.
fn has_window(program: &Path) -> bool {
    const DRAWS: [&[u8]; 9] = [
        b"libX11.so",
        b"libX11-xcb.so",
        b"libwayland-client.so",
        b"libgtk-",
        b"libQt",
        b"libSDL",
        b"libglfw",
        b"libwebkit",
        b"libxcb.so",
    ]; // (not shown)
    const LONGEST: usize = 32;
    let Ok(mut file) = std::fs::File::open(program) else { return false };
    let mut piece = vec![0u8; 1 << 20];
    let mut kept = 0;
    loop {
        let Ok(read @ 1..) = file.read(&mut piece[kept..]) else { return false };
        let have = kept + read;
        let part = &piece[..have];
        let mut at = 0;
        while let Some(next) = part[at..].iter().position(|byte| *byte == b'l') {
            at += next;
            if DRAWS.iter().any(|name| part[at..].starts_with(name)) {
                return true;
            }
            at += 1;
        }
        kept = have.min(LONGEST);
        piece.copy_within(have - kept..have, 0);
    }
}

/// What a menu entry in the archive says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Entry {
    program: String,
    icon: String,
    categories: String,
    window: String,
    terminal: bool,
}

impl Entry {
    fn read(text: &str) -> Option<Entry> {
        let mut entry = Entry::default();
        let mut in_it = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                in_it = line == "[Desktop Entry]"; // (not shown)
                continue;
            }
            let Some((key, value)) = line.split_once('=').filter(|_| in_it) else { continue };
            let (key, value) = (key.trim(), value.trim());
            match key {
                "Exec" => {
                    let words = super::gog::words_of(value);
                    // `env NAME=value program`, as many are started.
                    let first = words.iter().find(|word| *word != "env" && !word.contains('='))?;
                    entry.program = first.rsplit('/').next().unwrap_or(first).to_string();
                }
                "Icon" => entry.icon = value.rsplit('/').next().unwrap_or(value).to_string(),
                "Categories" => {
                    let plain = |c: char| c.is_ascii_alphanumeric() || c == ';' || c == '-';
                    entry.categories = value.chars().filter(|c| plain(*c)).take(200).collect();
                }
                "StartupWMClass" => entry.window = value.chars().filter(|c| !c.is_control()).take(100).collect(),
                "Terminal" => entry.terminal = value.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
        (!entry.program.is_empty()).then_some(entry)
    }
}

/// The app's picture among the files: the one its menu entry names, else one called as
/// the app is, else one called "icon" or "logo". The largest, by the size in its name
/// or its folder's.
fn icon_among<'a>(files: impl Iterator<Item = &'a String>, named: Option<&str>, wanted: &[String]) -> Option<String> {
    let mut best: Option<((u32, u32), &String)> = None;
    for file in files {
        let name = file.rsplit('/').next().unwrap_or(file);
        let Some((stem, ending)) = name.rsplit_once('.') else { continue };
        let ending = ending.to_ascii_lowercase();
        if !matches!(ending.as_str(), "png" | "svg") {
            continue;
        }
        let rank = if named.is_some_and(|named| named == stem || named == name) {
            3
        } else if wanted.contains(&plain(stem)) {
            2
        } else if matches!(stem.to_ascii_lowercase().as_str(), "icon" | "logo") {
            1
        } else {
            continue;
        };
        // `256x256/apps/lumen.png`, `lumen_128.png`. (A drawing is sharp at any size.)
        let numbers = file.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<u32>().ok());
        let size = if ending == "svg" { 300 } else { numbers.filter(|n| (16..=1024).contains(n)).max().unwrap_or(100) };
        // (Past 512 a menu gains nothing by it.)
        let score = (rank, if size > 512 { 200 } else { size });
        if best.is_none_or(|(least, _)| score > least) {
            best = Some((score, file));
        }
    }
    best.map(|(_, file)| file.clone())
}

/// What the store's own menu entry for this program should say, from the entry that
/// came with it.
pub(super) fn menu_of(dirs: &Dirs, program: &Path) -> Option<Menu> {
    Some(came_with(&folder_of(dirs, program)?)?.menu)
}

/// The program's own picture, where it is in its folder.
pub(super) fn icon_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    let app = std::fs::canonicalize(folder_of(dirs, program)?.join("app")).ok()?; // (not shown)
    let named = menu_of(dirs, program)?.icon;
    let icon = std::fs::canonicalize(app.join(&named)).ok().filter(|_| !named.is_empty())?;
    (icon.starts_with(&app) && icon.is_file()).then_some(icon)
}

/// A path as a word of a shell's.
fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
}

/// What starts the program. One used in a terminal, started from the menu or the store,
/// has none: one is opened for it. There it is run; a tool that only prints how it is
/// used and ends (most of them) leaves the person in that folder of commands with the
/// words still to read, instead of a window that is gone at once.
/// [Which terminals there are and how each is told what to run is `find_terminal`'s list.]
fn starter(program: &Path, terminal: bool) -> String {
    let program = quoted(program);
    if !terminal {
        return format!("#!/bin/sh\nexec {program} \"$@\"\n");
    }
    format!(
        r#"#!/bin/sh
program={program}
if [ "$1" = --in-terminal ]; then
  shift
  before=$(date +%s)
  "$program" "$@"
  ended=$?
  [ $(($(date +%s) - before)) -gt 2 ] && exit $ended
  PATH="$(dirname "$program"):$PATH"
  export PATH
  exec "${{SHELL:-/bin/sh}}"
fi
if [ -t 0 ] || [ -t 1 ]; then exec "$program" "$@"; fi
for terminal in "konsole -e" "gnome-terminal --" "kgx -e" "ptyxis --" "xfce4-terminal -x" "alacritty -e" "kitty" "foot" "x-terminal-emulator -e" "xterm -e"; do
  command -v "${{terminal%% *}}" >/dev/null 2>&1 && exec $terminal "$0" --in-terminal "$@"
done
echo "It is used in a terminal, and none was found." >&2
exit 1
"#
    )
}

/// The marker in a command the store wrote, before the folder it is for.
const COMMAND_OF: &str = "# Crumpet Market put this here, for "; // (not shown)

/// The person's own folder of commands, where they have the usual one.
fn commands(dirs: &Dirs) -> Option<PathBuf> {
    let home = dirs.menu.parent()?.parent()?.parent()?;
    (dirs.menu == home.join(".local/share/applications")).then(|| home.join(".local/bin"))
    // (not shown)
}

/// What a program is typed as: its name up to the word that says its version, system or
/// processor. A whole word, so that `kube-vip` stays that.
fn typed(name: &str) -> &str {
    const SYSTEMS: [&str; 16] = [
        "linux", "linux64", "linux32", "x86", "x64", "x32", "amd64", "i386", "i686", "aarch64", "arm64", "arm",
        "armv7", "armhf", "musl", "unknown",
    ]; // (not shown)
    let says = |word: &str| {
        let word = word.to_ascii_lowercase();
        let number = word.strip_prefix('v').unwrap_or(&word);
        SYSTEMS.contains(&word.as_str()) || number.starts_with(|c: char| c.is_ascii_digit())
    };
    let words = name.match_indices(['-', '_', '.']).filter(|(at, _)| *at > 0);
    let end = words.map(|(at, _)| at).find(|at| says(name[at + 1..].split(['-', '_', '.']).next().unwrap_or_default()));
    &name[..end.unwrap_or(name.len())]
}

/// Is this file a command the store wrote for the program in `folder`?
fn is_command_of(file: &Path, folder: &Path) -> bool {
    std::fs::read_to_string(file)
        .is_ok_and(|text| text.lines().nth(1) == Some(&format!("{COMMAND_OF}{}", folder.display())))
}

/// A program used in a terminal is typed there: give it its command in `~/.local/bin`.
/// Never in place of something that is there, nor of a command the system has.
fn give_command(dirs: &Dirs, folder: &Path, mut came: CameWith) {
    let had = came.command.take();
    let made = (|| {
        let bin = commands(dirs).filter(|_| came.terminal)?;
        let program = Path::new(&came.program);
        // (`kubectl-linux-amd64` is typed `kubectl`.)
        let whole = program.file_name()?.to_string_lossy().to_string();
        let name = typed(&whole);
        let safe =
            !name.starts_with(['-', '.']) && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+".contains(c));
        let file = bin.join(name);
        let taken = std::fs::symlink_metadata(&file).is_ok() && !is_command_of(&file, folder);
        let elsewhere = dirs.programs.iter().any(|dir| *dir != bin && dir.join(name).exists());
        if !safe || taken || elsewhere {
            return None;
        }
        let starts = quoted(&folder.join("app").join(program)); // (not shown)
        let text = format!("#!/bin/sh\n{COMMAND_OF}{}\nexec {starts} \"$@\"\n", folder.display());
        std::fs::create_dir_all(&bin).ok()?;
        std::fs::write(&file, text).ok()?;
        may_run(&file).ok()?;
        Some(file)
    })();
    if let Some(had) = had.filter(|had| Some(had) != made.as_ref() && is_command_of(had, folder)) {
        let _ = std::fs::remove_file(had);
    }
    came.command = made;
    if let Ok(list) = serde_json::to_vec(&came) {
        let _ = std::fs::write(folder.join(CAME_WITH), list);
    }
}

/// Remove a program that was unpacked here: its folder, with what it saved in there,
/// and its command. Whether it went.
pub(super) fn remove(folder: &Path) -> bool {
    let command = came_with(folder).and_then(|came| came.command);
    if let Some(command) = command.filter(|command| is_command_of(command, folder)) {
        let _ = std::fs::remove_file(command);
    }
    std::fs::remove_dir_all(folder).is_ok()
}

#[cfg(test)]
mod tests;
