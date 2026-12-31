//! Taking an app off the device again: who does it, and the part that needs no question
//! and no password of the system's, done.

use crate::install::{self, Dirs};
use crumpet_fetch::error::Result;
use crumpet_fetch::library::{InstalledApp, Library};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::source::linuxbrew::FORMULA;
use crumpet_fetch::source::{flathub, flatpaks};
use std::path::Path;

/// Who takes an app off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum By {
    /// Steam, which asks first: it is opened at this address.
    Steam(String),
    /// Flatpak. `store` is the one the person added that it came from, and `from_file`
    /// that it came from a downloaded file.
    Flatpak { key: String, store: Option<String>, from_file: bool },
    /// The system's package manager, or Scoop or Homebrew (see [`install::removal`]). `from_file` is that a
    /// package file became it.
    Package { id: AppId, from_file: bool },
    /// It is among the files of the game or app it is for ([`crate::community`]).
    AddOn(AppId),
    /// Its files are in the store's own folder, and go.
    Files,
}

/// Who takes the app `id` off, by the library's `entry` for it where it has one. None
/// where there is none: nothing here knows how it came.
pub fn by_whom(id: &str, entry: Option<&InstalledApp>) -> Option<By> {
    let app = AppId::parse(id)?;
    let flatpak = |key: &str, store: Option<&str>, from_file| By::Flatpak {
        key: key.to_string(),
        store: store.map(String::from),
        from_file,
    };
    match app.source {
        SourceKind::Steam => return Some(By::Steam(format!("steam://uninstall/{}", app.key))), // (not shown)
        SourceKind::Flathub => return Some(flatpak(&app.key, None, false)),
        SourceKind::FlatpakStore => {
            return app.key.split_once('/').map(|(store, key)| flatpak(key, Some(store), false))
        }
        _ if crate::community::is_one(&app) => return Some(By::AddOn(app)),
        _ => {}
    }
    let entry = entry?;
    if let Some(package) = AppId::parse(&entry.package) {
        return Some(By::Package { id: package, from_file: true });
    }
    if install::flatpak_app_id_ok(&entry.flatpak) {
        return Some(flatpak(&entry.flatpak, None, true));
    }
    // What the system's own tools look after, or Scoop and Homebrew, except a Windows program
    // that was set up in the store's own folder. (Homebrew's Mac apps are files like any.)
    let by_system = matches!(
        app.source,
        SourceKind::Pacman
            | SourceKind::Aur
            | SourceKind::Apt
            | SourceKind::Dnf
            | SourceKind::Zypper
            | SourceKind::Apk
            | SourceKind::Snap
            | SourceKind::OpenStore
            | SourceKind::Winget
            | SourceKind::Scoop
    ) || app.key.starts_with(FORMULA) && app.source == SourceKind::Homebrew;
    let by_system = by_system && !entry.store_managed;
    Some(if by_system { By::Package { id: app, from_file: false } } else { By::Files })
}

/// What went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gone {
    /// It is off the device.
    Uninstalled,
    /// Extra content for a game: out of the library, and its files stay among the game's.
    StaysInTheGame,
    /// Only out of the library: what is on the device was not put there by a Crumpet app.
    OutOfTheLibrary,
}

/// Take off what is Flatpak's, or in the store's own folder, and then out of the library.
/// `added` are the Flatpak stores the person added. Waits until it is done, so not on the
/// window's thread. What Flatpak did not take off (a password not given, say) stays in the
/// library, and the error says why.
pub fn flatpak(
    id: &str,
    (key, store, from_file): (&str, Option<&str>, bool),
    dirs: &Dirs,
    added: &[flatpaks::Added],
    save: crate::carry::Save,
) -> Result<Gone> {
    // From a file or an added store it is the person's own copy: the last of the folders.
    let roots = match from_file || store.is_some() {
        true => dirs.flatpak_roots.last().map_or(&[][..], std::slice::from_ref),
        false => &dirs.flatpak_roots[..],
    };
    let taken = match store {
        Some(store) => install::uninstall_from_store(dirs, store, key).map(|_was_there| ()),
        None => install::uninstall_flatpak(dirs, key, from_file, added),
    };
    // (Taken off some other way meanwhile: it is as gone as was asked.)
    if let Err(why) = taken {
        if flathub::is_installed(roots, key) {
            return Err(why);
        }
    }
    save(&mut |library| {
        library.remove(id);
    })?;
    // The runtimes nothing else uses go after it, as the system's own app stores do. Not
    // waited for: the app is gone, and that can take a minute.
    let unused = ["uninstall", "--unused", "--noninteractive", "--assumeyes"].map(String::from);
    let _ = install::launch_with(&dirs.flatpak, &unused);
    Ok(Gone::Uninstalled)
}

/// The same for an add-on: out of its game or app, with what only came along for it. What is
/// to be said of it, where something of it stays. In the library until it is gone.
pub fn add_on(
    id: &AppId,
    dirs: &Dirs,
    platform: &crumpet_fetch::platform::Platform,
    save: crate::carry::Save,
) -> Result<Option<String>> {
    let kept = crate::community::remove(dirs, platform, id, &mut || true)?;
    save(&mut |library| {
        library.remove(&id.to_string());
    })?;
    Ok(kept)
}

/// The same for what is in the store's own folder. Out of the library first, so that what
/// is half gone is not offered to be opened; with a game goes the extra content put into it.
/// Where that could not be written down, or files stay, it is in the library again, to be
/// tried another time, and the error says so.
pub fn files(id: &str, dirs: &Dirs, save: crate::carry::Save) -> Result<Gone> {
    let mut removed = None;
    let (mut before, mut left) = (Vec::new(), Library::default());
    let written = save(&mut |library| {
        before = library.library.clone();
        removed = library.remove(id);
        left = library.clone();
    });
    let put_back = || {
        let went = before.iter().filter(|app| left.installed(&app.id).is_none());
        let went: Vec<InstalledApp> = went.cloned().collect();
        // (In the app's own copy at least, which is what it shows.)
        let _ = save(&mut |library| {
            for app in &went {
                if library.installed(&app.id).is_none() {
                    library.library.push(app.clone());
                }
            }
        });
    };
    if let Err(why) = written {
        put_back();
        return Err(why);
    }
    let Some(entry) = removed else { return Ok(Gone::OutOfTheLibrary) };
    if !entry.inside.is_empty() {
        return Ok(Gone::StaysInTheGame);
    }
    let gone = install::take_off(dirs, &left, &entry).inspect_err(|_| put_back())?;
    install::remove_menu_entry(dirs, id);
    // (Nothing there any more is as gone as was asked.)
    let nothing_there = entry.store_managed && entry.path.as_deref().is_some_and(|path| !Path::new(path).exists());
    Ok(if gone || nothing_there { Gone::Uninstalled } else { Gone::OutOfTheLibrary })
}

#[cfg(test)]
mod tests;
