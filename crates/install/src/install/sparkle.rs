//! Updating an app that is already on a Mac to the version its maker offers (see finding's
//! `source::sparkle`): fetched, checked against the key the app itself carries, unpacked,
//! and put in the app's place.
//!
//! The app that is there is not touched until the new one is whole beside it, and comes
//! back if the last step fails. What an app keeps for the person is not in it on a Mac, so
//! settings and documents are not part of this.
//! [Tried on GitHub's Macs: with an app made for it, and with a maker's own (Rectangle,
//! from an old version) on an Intel one.]

use super::journal;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::platform::Platform;
use crumpet_fetch::source::sparkle::{
    find, folders, installed_at, is_the_makers, offered, Installed, Mac, Newer, Offer,
};
use crumpet_fetch::told::{Action, Told, NAME};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The signature is over the whole file at once, which has to be in memory for it.
const MOST: u64 = 3 << 30;

/// The version somebody was shown and asked for: where its file is, and whether they were
/// told that its maker wants it chosen (it may need a new licence, and the old one goes).
pub struct Asked<'a> {
    pub url: &'a str,
    pub knowing: bool,
}

/// What to put in now, of what the feed has: only the version that was asked for. The page
/// may have been open for hours, and its maker may have published one since that is to be
/// chosen. None where there is nothing newer any more: the app brought itself up to date.
fn still_as_asked(now: Newer, asked: &Asked) -> Result<Option<Offer>> {
    match now {
        Newer::Nothing => Ok(None),
        Newer::Offered(offer) if offer.url == asked.url && (asked.knowing || !offer.asks) => Ok(Some(*offer)),
        _ => Err(not_updated("What its maker offers this Mac has changed since you looked. Look for updates again.")),
    }
}

/// Update the app whose bundle's identifier is `bundle`. False where it has the newest
/// version already, and nothing was done.
pub fn update(
    http: &dyn Http,
    dirs: &Dirs,
    bundle: &str,
    asked: &Asked,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<bool> {
    if !cfg!(target_os = "macos") {
        return Err(only_on_a_mac());
    }
    put_back_what_was_cut_off(&folders());
    let here = find(bundle)?;
    let Some(offer) = still_as_asked(offered(http, &here, Mac::of(&Platform::detect()))?, asked)? else {
        journal::note("It is up to date already"); // (not shown)
        return Ok(false);
    };
    can_be_replaced(&here)?;
    if offer.size > MOST {
        return Err(not_updated("The new version is larger than Crumpet Market can check."));
    }
    let folder = dirs.cache.join("mac-updates"); // (not shown)
    std::fs::create_dir_all(&folder)?;
    let name = offer.url.split(['?', '#']).next().and_then(|url| url.rsplit('/').next()).unwrap_or_default();
    let file = folder.join(crumpet_fetch::plan::safe_file_name(name));
    let done = http
        .download(&offer.url, &file, &mut |so_far, total| so_far <= MOST && progress(so_far, total))
        .and_then(|_| take(&file, &here, &offer.signature, &offer.build));
    let _ = std::fs::remove_file(&file);
    done.map(|_| true)
}

pub(super) fn only_on_a_mac() -> Error {
    Error::Unsupported("This is only for a Mac.".to_string())
}

/// Put a fetched file in the app's place, if it is its maker's.
fn take(file: &Path, here: &Installed, signature: &str, build: &str) -> Result<()> {
    // Before anything of it is opened.
    if !is_the_makers(&here.key, &std::fs::read(file)?, signature) {
        return Err(Told::new(format!("The new version of {NAME} is not signed by its maker, so it was not installed."))
            .plain("The new version is not signed by its maker, so it was not installed.")
            .detail("Every update is signed with a key that the app you have knows. This file was not signed with it, or was changed on its way.")
            .with_log()
            .into());
    }
    put_in_place(file, here, build)
}

/// The power went between the two moves of an update: the app is there under our name for
/// the old one only, and nowhere to be seen. Given its own again. (To be asked as a client
/// starts, too: the person finds the app gone, and does not think of updating it.) An old
/// one whose new one is there, or that was being deleted already, is deleted.
pub fn put_back_what_was_cut_off(folders: &[PathBuf]) {
    let inside = |folder: &PathBuf| -> Vec<PathBuf> {
        std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect()
    };
    let there: Vec<PathBuf> = folders.iter().flat_map(inside).collect();
    // (An app may be in its maker's folder in there: see finding's `apps_in`.)
    let is_app = |path: &Path| path.extension().is_some_and(|ending| ending == "app");
    let is_plain = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|there| there.is_dir());
    let is_makers = |path: &Path| !is_app(path) && !name_of(path).starts_with('.') && is_plain(path);
    let deeper = there.iter().filter(|path| is_makers(path)).flat_map(inside);
    for left in there.iter().cloned().chain(deeper) {
        let name = name_of(&left);
        let Some(name) = name.strip_prefix('.') else { continue };
        if name.strip_suffix(".crumpet-gone").is_some_and(|app| app.ends_with(".app")) {
            // (not shown)
            let _ = std::fs::remove_dir_all(&left);
            continue;
        }
        let app = name.strip_suffix(".crumpet-old").filter(|app| app.ends_with(".app")); // (not shown)
        let Some(app) = app.map(|app| left.with_file_name(app)) else { continue };
        if std::fs::symlink_metadata(&app).is_ok() {
            delete_old(&app, &left);
            continue;
        }
        let done = std::fs::rename(&left, &app);
        let line = format!("An update was cut off: {} put back: {done:?}", app.display()); // (not shown)
        journal::note(line);
    }
}

/// Delete the version before of `app`. Under another name first: deleting takes a while, and
/// one that is cut off in the middle of it is not to be taken for an app to put back.
fn delete_old(app: &Path, old: &Path) {
    let gone = place_beside(app, "gone"); // (not shown)
    let _ = std::fs::remove_dir_all(&gone);
    if let Err(why) = std::fs::rename(old, &gone).and_then(|_| std::fs::remove_dir_all(&gone)) {
        let line = format!("The version before was left at {}: {why}", gone.display()); // (not shown)
        journal::note(line);
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

fn not_updated(why: &str) -> Error {
    Told::new(format!("{NAME} could not be updated."))
        .plain("This could not be updated.")
        .detail(why)
        .action(Action::TryAgain)
        .with_log()
        .into()
}

fn say(program: &str, words: &[&std::ffi::OsStr]) -> Result<Output> {
    let out = Command::new(program).args(words).stdin(Stdio::null()).output()?;
    if !out.status.success() {
        journal::note_said(program, &String::from_utf8_lossy(&out.stderr)); // (not shown)
    }
    Ok(out)
}

/// Nothing is put in the place of an app that is open: it would lose what it runs from.
fn is_closed(here: &Installed) -> Result<()> {
    // (The system says where each program's file is, in full, with every link followed.
    // `ps` would cut a long one short, and write letters it does not know as signs.)
    let app = std::fs::canonicalize(&here.path)?;
    if running().iter().any(|program| program.starts_with(&app)) {
        return Err(Told::new(format!("Close {NAME} to update it."))
            .plain("Close the app to update it.")
            .detail("The new version takes the place of the one you have, which cannot be done while it is open.")
            .action(Action::TryAgain)
            .into());
    }
    Ok(())
}

/// The files of all programs that run now.
#[cfg(target_os = "macos")]
fn running() -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    // Safe: the list is as long as it is said to be, and room is left for those that
    // start between the two questions.
    let mut pids =
        vec![0 as libc::pid_t; unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) }.max(0) as usize + 64];
    let bytes = std::mem::size_of_val(&pids[..]) as libc::c_int;
    let known = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) }.max(0) as usize;
    pids.truncate(known);
    let file = |pid: libc::pid_t| {
        let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // Safe: it writes no more than it is told there is room for.
        let long = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        path.truncate(long.max(0) as usize);
        (!path.is_empty()).then(|| PathBuf::from(std::ffi::OsString::from_vec(path)))
    };
    pids.into_iter().filter_map(file).collect()
}

#[cfg(not(target_os = "macos"))]
fn running() -> Vec<PathBuf> {
    Vec::new()
}

/// Is it closed, and may this person change it?
fn can_be_replaced(here: &Installed) -> Result<()> {
    is_closed(here)?;
    // One an administrator put there (its maker's installer did) can be moved and not
    // deleted: the old one would stay, and stand in the way of every update after this.
    if !is_mine(&here.path) {
        return Err(not_updated("Your account may not change it. The app can update itself."));
    }
    // Tried, not worked out: macOS has several reasons to refuse.
    let beside = place_beside(&here.path, "trial"); // (not shown)
    if std::fs::create_dir(&beside).is_err() {
        return Err(not_updated("Your account may not change the folder it is in. The app can update itself."));
    }
    let _ = std::fs::remove_dir(&beside);
    Ok(())
}

fn is_mine(app: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Safe: it takes nothing and cannot fail.
        let me = unsafe { libc::geteuid() };
        [app.to_path_buf(), app.join("Contents")] // (not shown)
            .iter()
            .all(|place| std::fs::metadata(place).is_ok_and(|there| there.uid() == me))
    }
    #[cfg(not(unix))]
    app.exists()
}

/// A hidden name of our own in the folder the app is in, so that going from one to the
/// other is one move.
fn place_beside(app: &Path, what: &str) -> PathBuf {
    app.with_file_name(format!(".{}.crumpet-{what}", name_of(app))) // (not shown)
}

/// Unpack `file`, find the app `here` in it at its version `build`, and put it in place.
fn put_in_place(file: &Path, here: &Installed, build: &str) -> Result<()> {
    let work = place_beside(&here.path, "new"); // (not shown)
    let old = place_beside(&here.path, "old"); // (not shown)
    let _ = std::fs::remove_dir_all(&work);
    // One is still there only where this was cut off between the two moves: then it is
    // the app itself.
    if old.exists() {
        match here.path.exists() {
            true => delete_old(&here.path, &old),
            false => std::fs::rename(&old, &here.path)?,
        }
    }
    std::fs::create_dir(&work)?;
    let done = unpack(file, &work).and_then(|_| {
        let new = app_in(&work, &here.bundle).ok_or_else(|| not_updated("The download has no such app in it."))?;
        if new.build != build {
            return Err(not_updated("The download holds another version than its maker says."));
        }
        // An app that Apple knows the maker of stays that maker's, whoever has the key.
        is_from_the_same(here, &new.path)?;
        // (Again: fetching it may have taken minutes, in which it can have been opened.)
        is_closed(here)?;
        std::fs::rename(&here.path, &old)?;
        if let Err(why) = std::fs::rename(&new.path, &here.path) {
            std::fs::rename(&old, &here.path)?;
            return Err(why.into());
        }
        delete_old(&here.path, &old);
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&work);
    done
}

/// What a file is packed as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Packed {
    Zip,
    Tar,
    Disk,
}

/// By what is in it: an address does not always end in the file's name
/// (`…/download?build=170`).
fn packed_as(file: &Path) -> Result<Option<Packed>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut open = std::fs::File::open(file)?;
    let mut start = Vec::new();
    Read::by_ref(&mut open).take(512).read_to_end(&mut start)?;
    let tars: [&[u8]; 3] = [b"\x1f\x8b", b"BZh", b"\xfd7zXZ\0"];
    if start.starts_with(b"PK\x03\x04") {
        return Ok(Some(Packed::Zip));
    }
    if tars.iter().any(|tar| start.starts_with(tar)) || start.get(257..262) == Some(b"ustar") {
        return Ok(Some(Packed::Tar));
    }
    // A disk image says so in its last 512 bytes.
    let mut end = [0u8; 4];
    let is_disk = open.seek(SeekFrom::End(-512)).and_then(|_| open.read_exact(&mut end)).is_ok() && &end == b"koly";
    Ok(is_disk.then_some(Packed::Disk))
}

/// With macOS' own tools, which keep what an app's signature covers: links, and what is
/// written beside a file.
fn unpack(file: &Path, into: &Path) -> Result<()> {
    let packed = packed_as(file)?;
    let (file, into) = (file.as_os_str(), into.as_os_str());
    let opened = |out: Output| match out.status.success() {
        true => Ok(()),
        false => Err(not_updated("The download could not be opened.")),
    };
    if packed == Some(Packed::Zip) {
        return opened(say("/usr/bin/ditto", &["-x".as_ref(), "-k".as_ref(), file, into])?);
        // (not shown)
    }
    if packed == Some(Packed::Tar) {
        return opened(say("/usr/bin/tar", &["-xf".as_ref(), file, "-C".as_ref(), into])?);
        // (not shown)
    }
    if packed != Some(Packed::Disk) {
        return Err(not_updated(
            "The new version comes in a form that Crumpet Market cannot put in place. The app can update itself.",
        ));
    }
    let disk = Path::new(into).join(".disk"); // (not shown)
    std::fs::create_dir(&disk)?;
    let shown = ["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]; // (not shown)
    let mut words: Vec<&std::ffi::OsStr> = shown.iter().map(std::ffi::OsStr::new).collect();
    words.extend([disk.as_os_str(), file]);
    opened(say("/usr/bin/hdiutil", &words)?)?;
    let copied = std::fs::read_dir(&disk).map_err(Error::from).and_then(|inside| {
        // (Beside the app there is a link to Applications, and a picture.)
        for entry in inside.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) && path.extension().is_some_and(|e| e == "app") {
                opened(say(
                    "/usr/bin/ditto",
                    &[path.as_os_str(), Path::new(into).join(entry.file_name()).as_os_str()],
                )?)?;
            }
        }
        Ok(())
    });
    let _ = say("/usr/bin/hdiutil", &["detach".as_ref(), "-force".as_ref(), disk.as_os_str()]); // (not shown)
    let _ = std::fs::remove_dir(&disk);
    copied
}

/// The app with this identifier among what was unpacked, there or one folder down.
fn app_in(folder: &Path, bundle: &str) -> Option<Installed> {
    let folders = |folder: &Path| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect()
    };
    let is_app = |path: &PathBuf| path.extension().is_some_and(|ending| ending == "app");
    let (apps, others): (Vec<_>, Vec<_>) = folders(folder).into_iter().partition(is_app);
    let deeper = others.iter().flat_map(|folder| folders(folder)).filter(is_app);
    apps.into_iter().chain(deeper).filter_map(|path| installed_at(&path)).find(|app| app.bundle == bundle)
}

/// Is the new app whole by its own signature, and by whom Apple says the one here is?
fn is_from_the_same(here: &Installed, new: &Path) -> Result<()> {
    let codesign = "/usr/bin/codesign"; // (not shown)
                                        // What an app has to be to count as this one ("designated => anchor apple generic and
                                        // …"). One its maker did not sign with Apple's certificate has nothing of the kind, or
                                        // only a sum of this very version: then the maker's own key is what there is.
    let out = say(codesign, &["-d".as_ref(), "-r-".as_ref(), here.path.as_os_str()])?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let wanted = text.lines().find_map(|line| line.trim_start_matches("# ").strip_prefix("designated => ")); // (not shown)
    let Some(wanted) = wanted.filter(|wanted| wanted.contains("anchor apple")) else { return Ok(()) }; // (not shown)
    let rule = format!("-R={wanted}");
    let whole = say(codesign, &["--verify".as_ref(), "--deep".as_ref(), rule.as_ref(), new.as_os_str()])?;
    match whole.status.success() {
        true => Ok(()),
        false => {
            Err(Told::new(format!("The new version of {NAME} is signed by somebody else, so it was not installed."))
                .plain("The new version is signed by somebody else, so it was not installed.")
                .detail("Apple's signature on it is not the one on the app you have.")
                .with_log()
                .into())
        }
    }
}

#[cfg(test)]
mod tests;
