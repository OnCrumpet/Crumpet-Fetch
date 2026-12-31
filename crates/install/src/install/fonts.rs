//! Putting a font among the person's own, and taking it away. Each font has a folder of
//! its own with its files and its licence, so that removing it removes nothing else.
//!
//! Where that is: on Linux `~/.local/share/fonts`, which every program looks through; on
//! a Mac `~/Library/Fonts`; on Windows the folder it keeps a person's own fonts in, where
//! each file must also be named in the registry to be found.
//! [Tried on all three; on a Mac, an Intel one of GitHub's, whose programs saw the font
//! within a second.]

use super::journal;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::platform::Os;
use crumpet_fetch::source::fonts::{files_at, files_in, Files, API};
use std::path::{Path, PathBuf};

/// The folder in the person's fonts that holds the ones put there from here.
const OURS: &str = "crumpet"; // (not shown)
const LICENCE: &str = "LICENSE.txt"; // (not shown)
/// More than any family has, in files and in size: an answer that names more is not one.
const MOST_FILES: usize = 400;
const MOST_BYTES: u64 = 1 << 30;

/// Where this person's own fonts are.
fn own_fonts(dirs: &Dirs, os: Os) -> Option<PathBuf> {
    match os {
        // (Beside the folder with their app menu's entries: `~/.local/share`.)
        Os::Linux => Some(dirs.menu.parent()?.join("fonts")), // (not shown)
        Os::MacOs => Some(dirs.applications.parent()?.join("Library").join("Fonts")), // (not shown)
        Os::Windows => {
            let local = std::env::var_os("LOCALAPPDATA").filter(|folder| !folder.is_empty())?;
            Some(PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"))
            // (not shown)
        }
        _ => None,
    }
}

fn here() -> Os {
    match std::env::consts::OS {
        "windows" => Os::Windows, // (not shown)
        "macos" => Os::MacOs,     // (not shown)
        _ => Os::Linux,
    }
}

/// Is this a font that was put there from here, wherever the person's fonts are?
pub fn is_font(path: &Path) -> bool {
    let named =
        |path: Option<&Path>, name: &str| path.and_then(Path::file_name).is_some_and(|n| n.eq_ignore_ascii_case(name));
    named(path.parent(), OURS) && named(path.ancestors().nth(2), "fonts") // (not shown)
}

/// The font's id, from the address its files are read from.
fn id_in(url: &str) -> Option<&str> {
    let id = url.strip_prefix(API)?.strip_prefix("/v1/registry/families/")?.strip_suffix("/sources")?; // (not shown)
    crumpet_fetch::model::valid_key(crumpet_fetch::model::SourceKind::Fonts, id).then_some(id)
}

/// Fetch the font whose files are told at `url`, check every one, and put them in place
/// of the version that is there. The folder it is in.
pub fn install(
    http: &dyn Http,
    dirs: &Dirs,
    url: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    let place = own_fonts(dirs, here())
        .ok_or_else(|| Error::Unsupported("This device has no place for fonts of your own.".to_string()))?;
    let done = install_in(http, &place, url, progress, &forget);
    // (Also where it did not go through: the version before was told to go, and stayed.)
    if let Some(folder) = id_in(url).and_then(|id| in_use(&place.join(OURS), id)) {
        made_known(&folder);
    }
    done
}

/// The folder names a font may have, the first that is free being taken: its id, and
/// where Windows still holds an earlier version's files, that with a number (no font's
/// id has brackets in it).
fn names_for(id: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(id.to_string()).chain((2..100).map(move |n| format!("{id} ({n})")))
}

/// The folder font `id` is in now.
fn in_use(ours: &Path, id: &str) -> Option<PathBuf> {
    names_for(id).map(|name| ours.join(name)).find(|folder| folder.join(LICENCE).is_file())
}

/// Take a font's folder away. On Windows a program that shows the font holds its files,
/// and some may stay for now: its licence goes first, and a folder without one is what
/// is left of a font, for [`tidy`]. Says whether the font is gone, as far as anybody
/// who looks for it is concerned.
fn retire(folder: &Path) -> bool {
    let gone = std::fs::remove_file(folder.join(LICENCE)).is_ok();
    std::fs::remove_dir_all(folder).is_ok() || gone
}

/// Take away what is left of fonts whose files were held when they went.
fn tidy(ours: &Path) {
    for entry in std::fs::read_dir(ours).into_iter().flatten().flatten() {
        // (One that is being fetched has a name with a dot in front.)
        let left = !entry.file_name().to_string_lossy().starts_with('.') && !entry.path().join(LICENCE).exists();
        if left && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// [`install`] with the person's fonts in `place`. `leaving` is told the folder of the
/// version before, just before that goes.
fn install_in(
    http: &dyn Http,
    place: &Path,
    url: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    leaving: &dyn Fn(&Path),
) -> Result<PathBuf> {
    let id = id_in(url).ok_or_else(|| Error::Unsupported("That is not a font's address.".to_string()))?; // (not shown)
    let font = files_in(&http.get(&files_at(id))?)?;
    let ours = place.join(OURS);
    tidy(&ours);
    let now = in_use(&ours, id);
    // Fetched beside where it goes, so that putting it in place is one move; under a name
    // that is no font's, and whose files (`.part`) no program takes for fonts.
    let work = ours.join(format!(".{id}.new")); // (not shown)
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let done = fetch(http, &font, &work, progress).and_then(|_| {
        let free = || names_for(id).map(|name| ours.join(name)).find(|folder| !folder.exists());
        let no_place = || Error::Unsupported("There is no folder left for the font.".to_string()); // (not shown)
        let Some(now) = now else {
            let folder = free().ok_or_else(no_place)?;
            std::fs::rename(&work, &folder)?;
            return Ok(folder);
        };
        leaving(&now);
        let before = ours.join(format!(".{id}.old")); // (not shown)
        let _ = std::fs::remove_dir_all(&before);
        if std::fs::rename(&now, &before).is_err() {
            // Windows moves no folder with a file in it that some program has open. The
            // new version goes beside it, as Windows' own installer of fonts does it, and
            // the one before goes when nothing holds it any more.
            let folder = free().ok_or_else(no_place)?;
            std::fs::rename(&work, &folder)?;
            retire(&now);
            return Ok(folder);
        }
        let folder = free().ok_or_else(no_place)?;
        if let Err(why) = std::fs::rename(&work, &folder) {
            let _ = std::fs::rename(&before, &now);
            return Err(why.into());
        }
        let _ = std::fs::remove_dir_all(&before);
        Ok(folder)
    });
    let _ = std::fs::remove_dir_all(&work);
    done
}

fn fetch(http: &dyn Http, font: &Files, work: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<()> {
    let total = font.files.iter().fold(0u64, |sum, file| sum.saturating_add(file.size));
    if font.files.len() > MOST_FILES || total > MOST_BYTES {
        return Err(Error::Unsupported("The font is larger than a font can be.".to_string()));
    }
    let mut before = 0;
    for file in &font.files {
        let (part, whole) = (work.join(format!("{}.part", file.name)), work.join(&file.name)); // (not shown)
        let actual = http.download(&file.url, &part, &mut |so_far, _| {
            let so_far = before + so_far;
            so_far <= MOST_BYTES && progress(so_far, Some(total.max(so_far)))
        })?;
        if !actual.eq_ignore_ascii_case(&file.sha256) {
            return Err(Error::DigestMismatch { expected: file.sha256.clone(), actual });
        }
        std::fs::rename(&part, &whole)?;
        before += std::fs::metadata(&whole)?.len();
    }
    std::fs::write(work.join(LICENCE), &font.licence)?;
    Ok(())
}

/// Take away a font that was put there from here. `None` where `path` is no such font's
/// folder on this computer; else whether it went.
pub fn remove(dirs: &Dirs, path: &Path) -> Option<bool> {
    let ours = own_fonts(dirs, here())?.join(OURS);
    if path.parent()? != ours || !path.file_name().is_some_and(|name| !name.to_string_lossy().starts_with('.')) {
        return None;
    }
    forget(path);
    let gone = retire(path);
    made_known(if gone { &ours } else { path });
    tidy(&ours);
    Some(gone)
}

/// Tell the system that fonts have come or gone, so that programs started from now on
/// know. A system that is not told finds out by itself, later.
#[cfg(not(windows))]
fn made_known(folder: &Path) {
    if !cfg!(target_os = "linux") {
        return;
    }
    let mut command = std::process::Command::new("fc-cache");
    command.arg(folder).stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Err(why) = command.status() {
        journal::note(format!("fc-cache did not run: {why}")); // (not shown)
    }
}

/// (Only Windows has to be told before a font's files go.)
#[cfg(not(windows))]
fn forget(_: &Path) {}

#[cfg(windows)]
use windows_fonts::{forget, made_known};

/// Windows finds a person's own font by a line in their registry, and this session's
/// programs by being told.
#[cfg(windows)]
mod windows_fonts {
    use super::journal;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    const KEY: &str = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Fonts"; // (not shown)

    #[link(name = "gdi32")]
    extern "system" {
        fn AddFontResourceW(file: *const u16) -> i32;
        fn RemoveFontResourceW(file: *const u16) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn SendNotifyMessageW(window: isize, message: u32, w: usize, l: isize) -> i32;
    }

    fn font_files(folder: &Path) -> Vec<PathBuf> {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
        let font = |path: &PathBuf| {
            path.extension()
                .is_some_and(|ending| ending.eq_ignore_ascii_case("ttf") || ending.eq_ignore_ascii_case("otf"))
        };
        files.filter(font).collect()
    }

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }

    /// Windows shows the font by the name inside its file; the line's own only has to be
    /// the one font's.
    fn line_of(file: &Path) -> String {
        let of = |path: Option<&Path>| {
            path.and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
        };
        format!("Crumpet {} {}", of(file.parent()), of(Some(file))) // (not shown)
    }

    fn registry(words: &[&str]) {
        let mut command = std::process::Command::new("reg");
        command.args(words).stdin(std::process::Stdio::null());
        let done = crumpet_fetch::platform::no_window(&mut command).output();
        if !done.as_ref().is_ok_and(|out| out.status.success()) {
            journal::note(format!("The registry was not changed: {done:?}")); // (not shown)
        }
    }

    fn tell() {
        const EVERYONE: isize = 0xffff;
        const FONTS_CHANGED: u32 = 0x001D;
        // Safe: a message with nothing in it, not waited for.
        unsafe { SendNotifyMessageW(EVERYONE, FONTS_CHANGED, 0, 0) };
    }

    pub fn made_known(folder: &Path) {
        for file in font_files(folder) {
            registry(&["add", KEY, "/v", &line_of(&file), "/t", "REG_SZ", "/d", &file.display().to_string(), "/f"]); // (not shown)
                                                                                                                     // Safe: a path that ends in a nul, read and not kept.
            unsafe { AddFontResourceW(wide(&file).as_ptr()) };
        }
        tell();
    }

    pub fn forget(folder: &Path) {
        for file in font_files(folder) {
            registry(&["delete", KEY, "/v", &line_of(&file), "/f"]); // (not shown)
                                                                     // Safe: as above. (Once for each time it was added.)
            unsafe { while RemoveFontResourceW(wide(&file).as_ptr()) != 0 {} };
        }
        tell();
    }
}

#[cfg(test)]
mod tests;
