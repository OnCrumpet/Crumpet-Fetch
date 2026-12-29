//! Updating an app that is already on a Mac to the version its maker offers (see finding's
//! `source::sparkle`): fetched, checked against the key the app itself carries, unpacked,
//! and put in the app's place.
//!
//! The app that is there is not touched until the new one is whole beside it, and comes
//! back if the last step fails. What an app keeps for the person is not in it on a Mac, so
//! settings and documents are not part of this.
//! [Tried on GitHub's Macs with an app made for it, not yet with a maker's own.]

use super::journal;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::platform::Platform;
use crumpet_fetch::source::sparkle::{find, installed_at, is_the_makers, offered, Installed, Mac};
use crumpet_fetch::told::{Action, Told, NAME};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The signature is over the whole file at once, which has to be in memory for it.
const MOST: u64 = 3 << 30;

/// Update the app whose bundle's identifier is `bundle`. Where it is, and its version now.
pub fn update(
    http: &dyn Http,
    dirs: &Dirs,
    bundle: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    if !cfg!(target_os = "macos") {
        return Err(Error::Unsupported("This is only for a Mac.".to_string()));
    }
    let here = find(bundle)?;
    let Some(offer) = offered(http, &here, Mac::of(&Platform::detect()))? else {
        journal::note("It is up to date already"); // (not shown)
        return Ok(here.path);
    };
    can_be_replaced(&here)?;
    if offer.size > MOST {
        return Err(not_updated("The new version is larger than Crumpet Market can check."));
    }
    let folder = dirs.cache.join("mac-updates"); // (not shown)
    std::fs::create_dir_all(&folder)?;
    let name = offer.url.split(['?', '#']).next().and_then(|url| url.rsplit('/').next()).unwrap_or_default();
    let file = folder.join(crumpet_fetch::plan::safe_file_name(name));
    let done = http.download(&offer.url, &file, &mut |so_far, total| so_far <= MOST && progress(so_far, total)).and_then(|_| {
        // Before anything of it is opened.
        if !is_the_makers(&here.key, &std::fs::read(&file)?, &offer.signature) {
            return Err(Told::new(format!("The new version of {NAME} is not signed by its maker, so it was not installed."))
                .plain("The new version is not signed by its maker, so it was not installed.")
                .detail("Every update is signed with a key that the app you have knows. This file was not signed with it, or was changed on its way.")
                .with_log()
                .into());
        }
        put_in_place(&file, &here, &offer.build)
    });
    let _ = std::fs::remove_file(&file);
    done.map(|_| here.path)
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

/// Is it closed, and may this person change it?
fn can_be_replaced(here: &Installed) -> Result<()> {
    let programs = here.path.join("Contents/MacOS"); // (not shown)
                                                     // (Every program there runs by its whole path: `ps` writes them out. Asked by exact
                                                     // text, since a path can hold anything a pattern would read as a sign.)
    let running = say("/bin/ps", &["-axo".as_ref(), "comm=".as_ref()])?; // (not shown)
    let inside = format!("{}/", programs.display());
    if String::from_utf8_lossy(&running.stdout).lines().any(|line| line.trim_start().starts_with(&inside)) {
        return Err(Told::new(format!("Close {NAME} to update it."))
            .plain("Close the app to update it.")
            .detail("The new version takes the place of the one you have, which cannot be done while it is open.")
            .action(Action::TryAgain)
            .into());
    }
    // Tried, not worked out: macOS has several reasons to refuse.
    let beside = place_beside(&here.path, "trial"); // (not shown)
    if std::fs::create_dir(&beside).is_err() {
        return Err(not_updated("Your account may not change the folder it is in. The app can update itself."));
    }
    let _ = std::fs::remove_dir(&beside);
    Ok(())
}

/// A hidden name of our own in the folder the app is in, so that going from one to the
/// other is one move.
fn place_beside(app: &Path, what: &str) -> PathBuf {
    let name = app.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    app.with_file_name(format!(".{name}.crumpet-{what}")) // (not shown)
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
            true => drop(std::fs::remove_dir_all(&old)),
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
        std::fs::rename(&here.path, &old)?;
        if let Err(why) = std::fs::rename(&new.path, &here.path) {
            std::fs::rename(&old, &here.path)?;
            return Err(why.into());
        }
        let _ = std::fs::remove_dir_all(&old);
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&work);
    done
}

/// With macOS' own tools, which keep what an app's signature covers: links, and what is
/// written beside a file.
fn unpack(file: &Path, into: &Path) -> Result<()> {
    let name = file.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let (file, into) = (file.as_os_str(), into.as_os_str());
    let opened = |out: Output| match out.status.success() {
        true => Ok(()),
        false => Err(not_updated("The download could not be opened.")),
    };
    if name.ends_with(".zip") {
        return opened(say("/usr/bin/ditto", &["-x".as_ref(), "-k".as_ref(), file, into])?);
        // (not shown)
    }
    if [".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tbz", ".tar.xz", ".txz"].iter().any(|ending| name.ends_with(ending)) {
        return opened(say("/usr/bin/tar", &["-xf".as_ref(), file, "-C".as_ref(), into])?);
        // (not shown)
    }
    if !name.ends_with(".dmg") {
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
