//! AppImages that cannot run as they are (no FUSE 2): unpacking one, and clearing
//! away what was put in place.

use super::launch::not_while_busy;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::library::{InstalledApp, Library};
use crumpet_fetch::model::{AppId, SourceKind};
use std::path::{Path, PathBuf};

/// The folder of an app that was unpacked, when `program` is the `AppRun` inside one.
pub fn unpacked_folder(program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    let is_one = program.file_name().is_some_and(|name| name == "AppRun")
        && folder.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("AppDir"));
    is_one.then(|| folder.to_path_buf())
}

/// Where an AppImage called `name` goes in the person's Applications folder: by that
/// name, unless a file there has it that is not this same app's (`mine`, what its entry
/// in the library is started by). Other apps publish under the same names, and people
/// keep programs of their own there: neither is ever replaced. Nor is the folder another
/// app was unpacked into, which this one would be if it were (see [`unpack_appimage`]).
pub(super) fn place_of_program(folder: &Path, name: &str, mine: Option<&Path>) -> PathBuf {
    super::name_not(folder, name, &|path| {
        let unpacked = path.with_extension("AppDir"); // (not shown)
        let anothers = |there: &Path, starts: &Path| std::fs::symlink_metadata(there).is_ok() && mine != Some(starts);
        anothers(path, path) || anothers(&unpacked, &unpacked.join("AppRun"))
    })
}

/// Copy a program to where it is started from, in one step: written beside it under
/// another name and moved there whole. A copy that fails (the disk is full) leaves the
/// version that was there, and one that is running is replaced all the same.
pub(super) fn copy_into_place(from: &Path, to: &Path) -> std::io::Result<()> {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let beside = to.with_file_name(format!(".{name}.{}.coming", std::process::id())); // (not shown)
    let copied = std::fs::copy(from, &beside).and_then(|_| {
        crumpet_fetch::library::on_disk(&beside);
        std::fs::rename(&beside, to)
    });
    if copied.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    copied
}

/// Unpack an AppImage into a folder beside it and give back the program to start.
///
/// An AppImage normally mounts itself with FUSE each time it starts. Asked to, it
/// will instead write its contents out as an ordinary folder, and the `AppRun` in
/// that folder starts the app with no FUSE involved, no package to install and no
/// password. The cost is disk: the app takes its full size rather than its packed one.
/// The AppImage itself is removed once the folder is in place. [Run for real with
/// Crumpet Browser's AppImage on Debian 13.]
pub fn unpack_appimage(appimage: &Path) -> Result<PathBuf> {
    use std::process::{Command, Stdio};
    let cannot = |why: &str| Error::Unsupported(format!("The app could not be unpacked: {why}"));
    let home = appimage.parent().ok_or_else(|| cannot("it has no folder"))?;
    let stem = appimage
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| cannot("it has no name"))?;
    let work = home.join(format!(".unpacking-{stem}"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let ran = not_while_busy(|| {
        Command::new(appimage)
            .arg("--appimage-extract")
            .current_dir(&work)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
    });
    let inside = work.join("squashfs-root");
    let whole = ran.is_ok_and(|status| status.success()) && inside.join("AppRun").exists();
    if !whole {
        let _ = std::fs::remove_dir_all(&work);
        return Err(cannot("it is not a kind of AppImage that can unpack itself"));
    }
    let folder = home.join(format!("{stem}.AppDir"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::rename(&inside, &folder)?;
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_file(appimage);
    let program = folder.join("AppRun");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(&program) {
            let mut permissions = meta.permissions();
            permissions.set_mode(permissions.mode() | 0o755);
            let _ = std::fs::set_permissions(&program, permissions);
        }
    }
    Ok(program)
}

/// The person removed an app: remove what the store placed for it (see
/// [`remove_placed`]), and whether that went. `entry` is what the library kept of it,
/// and `library` what is in it still. What another app there is started by too stays:
/// earlier versions could set two Windows programs up in one folder, and the other's
/// files are the other's. An app that was a Windows program before a version of it was
/// made for this system leaves that Windows behind too, which goes with it, as does the
/// Android app that one was before.
pub fn remove_app(dirs: &Dirs, library: &Library, entry: &InstalledApp) -> bool {
    take_off(dirs, library, entry).unwrap_or(false)
}

/// The same, with why some of it is on the disk still. `false` where there was nothing the
/// store placed for it.
pub fn take_off(dirs: &Dirs, library: &Library, entry: &InstalledApp) -> crumpet_fetch::Result<bool> {
    let anothers = |path: &Path| started_by_another(library, &entry.id, path);
    // A game of itch.io's is not taken away while it is installed or updated: what is left of
    // it would be put back, without what was saved in it. (The turn is held to the end.)
    let itchs = super::itch::folders_of(dirs, &entry.id);
    let removing = itchs.as_ref().map(|[own, _]| super::itch::Removing::of(own.clone()));
    if matches!(removing, Some(None)) {
        return Err(crate::said::files_stay());
    }
    let remove_or_why = if removing.is_some() { take_away } else { remove_or_why };
    // (An Android app first, which only Teacake can remove: where it did not, all of it
    // stays, for the person to try again. See `teacake::is_still_here`.)
    // (One outside this Applications folder is none that it could remove.)
    for left in entry.left_behind.iter().map(Path::new).filter(|left| crate::teacake::folder_of(dirs, left).is_some()) {
        if left.is_file() && !anothers(left) {
            remove_or_why(dirs, left)?;
        }
    }
    let own = entry.path.as_deref().filter(|_| entry.store_managed).map(Path::new);
    let gone = own.filter(|path| !anothers(path)).map_or(Ok(false), |path| remove_or_why(dirs, path));
    let windows = match AppId::parse(&entry.id) {
        Some(app) if app.source == SourceKind::Gog => {
            crate::winrun::folder_for(dirs, &format!("gog-game://{}/windows", app.key))
        }
        _ => crate::winrun::folder_for_app(dirs, &entry.id, None),
    };
    let left = entry.left_behind.iter().map(PathBuf::from).filter(|left| crate::winrun::is_launcher(left));
    let mut all = Ok(());
    for left in left.chain([windows.join("run")]) {
        // (By its folder: a try that got half way may have taken what starts it.)
        if left.parent().is_some_and(Path::is_dir) && !anothers(&left) {
            all = all.and(remove_or_why(dirs, &left).map(|_| ()));
        }
    }
    crate::nile::game_removed(dirs, library, &entry.id);
    // A game of itch.io's, all of it: one that was only unpacked, since nothing in it could be
    // started, is started by nothing, and is not the store's to start, but it did put it there.
    let only_unpacked = |folder: &Path| entry.path.as_deref() == folder.join("game").to_str(); // (not shown)
    let mut unpacked = false;
    for folder in itchs.into_iter().flatten() {
        unpacked |= std::fs::remove_dir_all(&folder).is_ok() && only_unpacked(&folder);
        if std::fs::symlink_metadata(&folder).is_ok() {
            all = all.and(Err(crate::said::files_stay()));
        }
    }
    all.and(gone).map(|gone| gone || unpacked)
}

/// All that goes with a program the store placed: its folder, where it has one of its own,
/// or the file. None where the store did not put it there.
fn whole_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    if !program.starts_with(&dirs.applications) {
        return None;
    }
    let folder = crate::winrun::folder_of(dirs, program)
        .or_else(|| crate::teacake::folder_of(dirs, program))
        .or_else(|| super::gog::folder_of(dirs, program))
        .or_else(|| super::epic::folder_of(dirs, program))
        .or_else(|| super::amazon::folder_of(dirs, program))
        .or_else(|| super::itch::folder_of(dirs, program))
        .or_else(|| unpacked_folder(program));
    Some(folder.unwrap_or_else(|| program.to_path_buf()))
}

/// Is this what another app in the library than `id` is started by? Earlier versions
/// could put two apps in one place.
pub(crate) fn started_by_another(library: &Library, id: &str, path: &Path) -> bool {
    let others = library.library.iter().filter(|app| !crumpet_fetch::model::same_app(&app.id, id));
    others.filter_map(|app| app.path.as_deref()).any(|other| Path::new(other) == path)
}

/// A newer version of the app `id` is in place under another name: remove the file of
/// the one before (`finish::Step::RemoveOld`), unless another app in `library` is
/// started by it. Whether it went. Never a game of itch.io's: what started the older version is
/// in the folder where the newer one is now, or, where that one runs through Proton instead, in
/// one with what the person saved, which goes when they remove the app.
pub fn remove_replaced(dirs: &Dirs, library: &Library, id: &str, old: &Path) -> bool {
    !started_by_another(library, id, old) && super::itch::folder_of(dirs, old).is_none() && remove_placed(dirs, old)
}

/// Remove what the store placed for an app: the file, or the whole folder of an app
/// that was unpacked. Only ever inside the store's own Applications folder. A game of itch.io's
/// that is being installed or updated stays, and the answer is no.
pub fn remove_placed(dirs: &Dirs, program: &Path) -> bool {
    remove_or_why(dirs, program).unwrap_or(false)
}

/// Whether it went, `false` where there was nothing of the store's; and where it, or some of
/// it, is there still, why.
fn remove_or_why(dirs: &Dirs, program: &Path) -> crumpet_fetch::Result<bool> {
    let itchs = super::itch::folder_of(dirs, program).map(|own| super::itch::Removing::of(own).map(Some));
    let windows = || crate::winrun::folder_of(dirs, program).map(|at| super::itch::Removing::of_windows(dirs, &at));
    match itchs.or_else(windows) {
        Some(None) => Err(crate::said::files_stay()),
        // (Held until it is gone.)
        _turn => take_away(dirs, program),
    }
}

/// The same, for whoever has the turn at a game of itch.io's already.
fn take_away(dirs: &Dirs, program: &Path) -> crumpet_fetch::Result<bool> {
    let Some(whole) = whole_of(dirs, program) else { return Ok(false) };
    // An Android app: Teacake has it, and is asked to remove it. (Where it could not, the
    // app is still there: see `teacake::remove`.)
    if crate::teacake::folder_of(dirs, program).is_some() {
        let removed = crate::teacake::remove(dirs, program);
        if let Err(e) = &removed {
            super::journal::note(format!("Not removed: {e}")); // (not shown)
        }
        return removed.map(|()| true);
    }
    // (A Windows program's folder holds its whole Windows; a game's, the game.)
    let went = match whole == program {
        true => std::fs::remove_file(program).is_ok(),
        false => std::fs::remove_dir_all(&whole).is_ok(),
    };
    match std::fs::symlink_metadata(&whole) {
        Ok(_) => Err(crate::said::files_stay()),
        Err(_) => Ok(went),
    }
}
