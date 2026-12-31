//! Installing a game from itch.io: one of the files its maker put there, for this system.
//!
//! On itch.io anybody can put up anything, and most of it is no installer: the game's files in
//! an archive, or one program that is the whole game. So a game gets a folder of its own, and
//! nothing that came in it is run by installing it.
//!
//! - **An archive** is unpacked by the store itself, plain names only, links only where they
//!   stay inside, and never more than a game can be.
//! - **A game for Linux** goes into `Applications/itch/<game>/game/`, with a small script of
//!   the store's beside it that starts it from its own folder.
//! - **A game for Windows**, on Linux, goes into a folder of its own with a Windows of its own
//!   beside it, as every Windows program does (`winrun`), and runs through Proton. On
//!   Windows it goes where a game for Linux does here, and is started as it is.
//! - **An installer for Windows** (told by the marks an installer has) is run in the game's
//!   own Windows, as any other is; on Windows itself it is opened.
//!
//! **What starts it** is what the maker says in the file itch.io has for that (`.itch.toml`,
//! <https://itch.io/docs/itch/integrating/manifest.html>): a program in the game's own folder
//! and the words it is told. Nothing else in it is followed: not an address, not a program
//! elsewhere, not what it wants installed first. Where nothing in it is called "play", the
//! program is the one that looks most like it (see `start_in`); where nothing does, the folder
//! is shown and nothing is said to be installed, unless a version that can be started is here,
//! which then stays.
//!
//! **A newer version** is put in place of the older one with what the person saved beside that
//! moved into it (see `gog::put_in_place`), never while the game is running, and by one of
//! Crumpet's apps at a time. What starts it is held until all of that is there (see
//! `Setting::replace`).
//!
//! itch.io's own app can run a game shut off from the person's files. That is that app's, not
//! something a game brings: here a game runs as any program does.
//!
//! [Run against made-up archives and a stand-in for Proton. No real file of itch.io's has been
//! fetched or unpacked: that takes an account.]

use super::carried::{self, Brought};
use super::gog::Kept;
use super::{Dirs, ForApp, Outcome};
use crumpet_fetch::account::ItchDownload;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::library::InstalledApp;
use crumpet_fetch::model::Asset;
use crumpet_fetch::platform::Os;
use crumpet_fetch::turn::Turn;
use crumpet_fetch_accounts::itch_account;
use std::cell::Cell;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

/// What starts a game for Linux, beside the game's folder.
const START: &str = "start.sh"; // (not shown)

/// What will start the version that is being put in its place, beside what starts the one before.
const START_NEXT: &str = ".crumpet-start-next"; // (not shown)

/// The folder a game from itch.io lives in, if `program` is what starts it: removing the game
/// is removing that folder. (One that runs through Proton is `winrun`'s.)
pub fn folder_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    let games = dirs.applications.join("itch"); // (not shown)
    let inside = program.strip_prefix(&games).ok()?;
    let Component::Normal(first) = inside.components().next()? else { return None };
    (inside.components().count() > 1).then(|| games.join(first))
}

/// Everything of this app's that installing it put here: the game's own folder, and the one
/// with a Windows beside it. A game that had a version for Linux and then only one for
/// Windows (or the other way round) has both, since what the person saved is in the older.
/// (`None` for an app of another source.)
pub(super) fn folders_of(dirs: &Dirs, id: &str) -> Option<[PathBuf; 2]> {
    use crumpet_fetch::model::{AppId, SourceKind};
    AppId::parse(id).filter(|app| app.source == SourceKind::Itch)?;
    let windows = crate::winrun::folder_for_app(dirs, id, None);
    Some([dirs.applications.join("itch").join(windows.file_name()?), windows]) // (not shown)
}

/// The turn at a game that is about to be removed: while it is held nobody installs it. The mark
/// that says so goes with the game.
pub(super) struct Removing {
    _alone: Turn,
    own: PathBuf,
}

impl Removing {
    /// `own` is the game's folder in `Applications/itch`, whether or not it has one. `None`
    /// while somebody installs or updates the game.
    pub(super) fn of(own: PathBuf) -> Option<Removing> {
        Some(Removing { _alone: Turn::now(&own)?, own })
    }

    /// The same for the folder with a Windows beside it, which goes by the same name; for one
    /// that is another source's there is nothing to wait for.
    pub(super) fn of_windows(dirs: &Dirs, folder: &Path) -> Option<Option<Removing>> {
        let name = folder.file_name().unwrap_or_default();
        let itchs = name.to_string_lossy().starts_with("itch-"); // (not shown)
        match itchs {
            true => Removing::of(dirs.applications.join("itch").join(name)).map(Some), // (not shown)
            false => Some(None),
        }
    }
}

impl Drop for Removing {
    /// (Before the turn is over, or it could be the next one's mark.)
    fn drop(&mut self) {
        let _ = std::fs::remove_file(crumpet_fetch::turn::lock_of(&self.own));
    }
}

/// Is a game of itch.io's still here? Asked after `install::remove_app` said no: it does while
/// the game is being installed or updated, and nothing of it was removed then. Its entry stays in
/// the library, or nothing would lead to the game any more.
pub fn is_still_here(dirs: &Dirs, entry: &InstalledApp) -> bool {
    folders_of(dirs, &entry.id).into_iter().flatten().any(|folder| folder.is_dir())
}

/// The scripts that start what is set up in one of a game's two folders, of which it has one:
/// ours, and `winrun`'s, whose line names what runs the program first.
fn scripts_in(home: &Path) -> [(PathBuf, usize); 2] {
    [(home.join(START), 0), (crate::winrun::launcher_of(home), 1)]
}

/// The program that a script of these starts.
fn program_of(script: &Path, place: usize) -> Option<PathBuf> {
    let words = crate::winrun::words_started(&std::fs::read_to_string(script).ok()?)?;
    words.into_iter().nth(place).map(PathBuf::from)
}

/// The program that starts what is set up in one of a game's two folders.
fn started_in(home: &Path) -> Option<PathBuf> {
    scripts_in(home).into_iter().find_map(|(start, place)| {
        let held = carried::held_of(&start);
        program_of(held.as_deref().unwrap_or(&start), place)
    })
}

/// An update was cut short while what starts the game was held: it gets its own name again. That
/// is the new version's once that one is in its place. (For whoever has the turn at the game.)
fn settle(home: &Path) {
    let into = home.join("game"); // (not shown)
    for (start, place) in scripts_in(home) {
        let next = home.join(START_NEXT);
        if carried::held_of(&start).is_some() {
            let is_new = !into.with_extension("unpacking").is_dir()
                && program_of(&next, place).is_some_and(|program| program.is_file());
            let is_new = is_new && std::fs::rename(&next, &start).is_ok();
            // (Not a step further where that fails: what stands in for it needs both.)
            if !is_new && carried::let_go(&start).is_err() {
                return;
            }
        }
    }
    carried::nothing_is_held(&home.join(START));
    let _ = std::fs::remove_file(home.join(START_NEXT));
}

/// Is the game running that is set up in this folder? One that its installer put into its Windows
/// is somewhere in there. (Not asked of the whole Windows: Proton leaves things running in it.)
fn is_running(home: &Path) -> bool {
    let program = started_in(home).filter(|program| program.starts_with(home.join("prefix"))); // (not shown)
    let installed = program.as_deref().and_then(Path::parent);
    super::gog::in_use(&home.join("game")) || installed.is_some_and(super::gog::in_use)
}

/// Where a file can be fetched from now, by the sign-in that is lent. The address is a key of
/// sorts, and is not to be written to the log.
pub(super) fn address_of(http: &dyn Http, file: &ItchDownload) -> Result<String> {
    let key = itch_account::lent().ok_or_else(crate::said::sign_in_to_itch)?;
    itch_account::file_address(http, &key, file)
}

/// Fetch the file and set the game up. See the module's own words.
pub fn carry_out(
    app: Option<ForApp>,
    http: &dyn Http,
    dirs: &Dirs,
    asset: &Asset,
    open: &dyn Fn(&Path) -> Result<()>,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    let not_here = || Error::Unsupported("That is not a game from itch.io for this device.".to_string());
    let file = ItchDownload::read(&asset.url).ok_or_else(not_here)?;
    let through_proton = match file.os {
        Os::Windows if cfg!(target_os = "linux") => true,
        Os::Windows if cfg!(windows) => false,
        Os::Linux if cfg!(target_os = "linux") => false,
        _ => return Err(not_here()),
    };
    // One folder for each game, by its id: a newer version finds the older one's.
    let id = app.map_or_else(|| format!("itch:{}", file.game), |app| app.id.to_string());
    let windows = crate::winrun::folder_for_app(dirs, &id, app.and_then(|app| app.here));
    let own = crate::winrun::folder_for_app(dirs, &id, None);
    let own = dirs.applications.join("itch").join(own.file_name().unwrap_or_default()); // (not shown)
    let home = if through_proton { &windows } else { &own };
    // Two apps of Crumpet's may be told to install it at once: they would unpack into one folder,
    // each clearing away what the other has begun.
    std::fs::create_dir_all(dirs.applications.join("itch"))?; // (not shown)
    let _alone = Turn::now(&own).ok_or_else(crate::said::already_downloading)?;
    [&own, &windows].into_iter().for_each(|home| settle(home));
    let here = app.and_then(|app| app.here).and_then(|entry| entry.path.as_deref()).map(Path::new);
    let before = started_before(here, [home, &own, &windows]);
    let older = || own.join(START).is_file() || crate::winrun::launcher_of(&windows).is_file();
    let done = (|| {
        // (Said before the many megabytes, and asked again before anything is replaced.)
        if is_running(home) {
            return Err(super::gog::with_what_is_aside(crate::said::close_the_game_first(), &home.join("game")));
        }
        // What runs it, before the game's many megabytes and not after.
        let runner = match through_proton {
            true => Some(crate::winrun::get_ready(home, http, dirs, progress)?),
            false => None,
        };
        let staged = super::staged_for(&dirs.downloads, asset);
        super::journal::note("Asking itch.io where the file is.");
        let address = address_of(http, &file)?;
        let sum = crumpet_fetch::http::download_signed(http, &address, &staged, progress)?;
        super::journal::note(format!("Fetched, SHA-256 {sum}. itch.io gives nothing to check it against.")); // (not shown)
        let set = Setting {
            older: older(),
            http,
            dirs,
            asset,
            open,
            accepted,
            home,
            own: &own,
            runner: runner.as_deref(),
            os: file.os,
            id: &id,
            before: before.as_deref(),
        };
        let done = set.up(&staged, progress);
        let _ = std::fs::remove_file(&staged);
        done
    })();
    match done {
        Ok(done) => Ok(with_what_stays(done, before.as_deref(), home, [&own, &windows])),
        Err(e) => {
            // (The mark of the turn goes where there is no game for it to be beside.)
            if !older() && !own.is_dir() {
                let _ = std::fs::remove_file(crumpet_fetch::turn::lock_of(&own));
            }
            Err(e)
        }
    }
}

/// The program that starts the version that is here now: by `here`, what the library says starts
/// it, else by what is in the first of its `folders` that says so.
fn started_before(here: Option<&Path>, folders: [&Path; 3]) -> Option<PathBuf> {
    let by_entry = here.and_then(|here| {
        let folder = here.parent()?;
        match folders.contains(&folder) {
            true => started_in(folder),
            // (On Windows it is the program itself.)
            false => folders.iter().any(|folder| here.starts_with(folder)).then(|| here.to_path_buf()),
        }
    });
    by_entry.or_else(|| folders.into_iter().find_map(started_in))
}

/// Say where the version before kept what it saved beside itself, where the new one is another
/// kind of thing (an installer's, a game for another system) and does not look there.
fn with_what_stays(mut done: Outcome, before: Option<&Path>, home: &Path, folders: [&Path; 2]) -> Outcome {
    let [own, windows] = folders;
    let kinds = [own.join("game"), windows.join("game"), windows.join("prefix")]; // (not shown)
    let kind = |program: &Path| kinds.iter().position(|kind| program.starts_with(kind));
    let (was, is) = (before.and_then(kind), started_in(home).as_deref().and_then(kind));
    if let (Some(folder), true) = (before.and_then(Path::parent), was.is_some() && is.is_some() && was != is) {
        let message = done.message;
        done.message =
            format!("{message} What the version before saved beside itself is still in {}.", folder.display());
    }
    done
}

/// One game being set up.
struct Setting<'a> {
    http: &'a dyn Http,
    dirs: &'a Dirs,
    asset: &'a Asset,
    open: &'a dyn Fn(&Path) -> Result<()>,
    accepted: &'a [String],
    /// The folder that is all this game's.
    home: &'a Path,
    /// The one the turn at the game is beside: the same, where it is no Windows program.
    own: &'a Path,
    /// What runs Windows programs, where the game is one and this is not Windows.
    runner: Option<&'a Path>,
    os: Os,
    id: &'a str,
    /// A version of it is here already, with what starts it.
    older: bool,
    /// The program that starts that version, wherever it is.
    before: Option<&'a Path>,
}

impl Setting<'_> {
    fn up(&self, staged: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<Outcome> {
        let name = super::safe_file_name(&self.asset.name);
        let into = self.home.join("game"); // (not shown)
        let fresh = into.with_extension("unpacking");
        let _ = std::fs::remove_dir_all(&fresh);
        std::fs::create_dir_all(&fresh)?;
        let start = match crumpet_fetch::source::itch::unpacks(&name) {
            true => unpack(staged, &name, &fresh, MOST, progress).and_then(|brought| {
                match start_in(&fresh, self.os, self.id) {
                    // Put over one that can be started, it would leave nothing that can.
                    None if self.older || start_in(&into, self.os, self.id).is_some() => {
                        Err(crate::said::nothing_starts_it())
                    }
                    start => Ok((start, brought)),
                }
            }),
            // One program that is the whole game, or its installer.
            false => move_to(staged, &fresh.join(&name)).and_then(|()| {
                starts(&fresh.join(&name), self.os).ok_or_else(|| {
                    Error::Unsupported("What itch.io sent is not a program for this system.".to_string())
                })?;
                let mut brought = Brought::default();
                brought.add_read(&fresh, Path::new(&name))?;
                Ok((Some(Start { program: PathBuf::from(&name), words: Vec::new() }), brought))
            }),
        };
        let (start, brought) = match start {
            Ok(whole) => whole,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&fresh);
                // (Nothing else is in it where the game was never here.)
                let _ = std::fs::remove_dir(self.home);
                return Err(e);
            }
        };
        let is_installer = |start: &Start| {
            self.os == Os::Windows
                && start.words.is_empty()
                && crate::winrun::installer_kind(&fresh.join(&start.program)) != crate::winrun::Installer::Unknown
        };
        let installer = start.as_ref().is_some_and(is_installer);
        if let (Some(_), Some(start), true) = (self.runner, &start, installer) {
            // (Begun, perhaps, while this was fetched.)
            let launcher = match is_running(self.home) {
                true => Err(crate::said::close_the_game_first()),
                false => self.install(start, (&fresh, brought), &into, progress),
            };
            let _ = std::fs::remove_dir_all(&fresh);
            let (launcher, kept) = launcher?;
            return Ok(done(&kept.said("Fetched from itch.io and set up to run through Proton."), &launcher, true));
        }
        // What was there is replaced only now that the new one is whole.
        let kept = self.replace((&fresh, brought), &into, start.as_ref())?;
        let Some(start) = start else {
            super::journal::note("Nothing in it looks like what starts it."); // (not shown)
            let _ = (self.open)(&into);
            return Ok(done(
                &kept.said("Unpacked, but nothing in it says what starts the game. Its folder is open."),
                &into,
                false,
            ));
        };
        let program = into.join(&start.program);
        super::journal::note(format!("Started by {}.", start.program.display())); // (not shown)
        match (self.runner, self.os) {
            (Some(_), _) => {
                let launcher = crate::winrun::launcher_of(self.home);
                Ok(done(&kept.said("Fetched from itch.io and set up to run through Proton."), &launcher, true))
            }
            (None, Os::Windows) if installer => {
                (self.open)(&program)?;
                Ok(done(
                    &kept.said("Fetched from itch.io. Its installer is open: follow it to finish."),
                    &program,
                    false,
                ))
            }
            // (Windows starts a program from the folder it lies in. The words its maker wants
            // it told are not passed on there.)
            (None, Os::Windows) => {
                Ok(done(&kept.said("Fetched from itch.io into your Applications folder."), &program, true))
            }
            (None, _) => {
                let launcher = self.home.join(START);
                Ok(done(&kept.said("Fetched from itch.io into your Applications folder."), &launcher, true))
            }
        }
    }
}

impl Setting<'_> {
    /// Put the new version, which `start` starts, in place of the one that is in `into`, and
    /// write what starts it. Neither can be started until what the person saved is in the new one
    /// (see `carried::hold_the_start`, for a game whose own folder has what starts it).
    ///
    /// Whenever that is cut short, what stands in for it starts the version that is in its place.
    /// [On Windows the program itself is what is started, and it is held only while files are
    /// moved: that ran in Wine, not on Windows.]
    fn replace(&self, (fresh, brought): (&Path, Brought), into: &Path, start: Option<&Start>) -> Result<Kept> {
        let place = || self.put_in_place(fresh, into, brought, start);
        let Some((start, script, text)) = self.script(fresh, into, start)? else { return place() };
        let next = self.home.join(START_NEXT);
        std::fs::write(&next, text)?;
        may_run(&next)?;
        std::fs::File::open(&next)?.sync_all()?;
        let held = carried::hold(&script, &instead(fresh, &into.join(&start.program), self.own));
        // Whoever was quicker has begun it by the script, which may not have come to the game yet.
        let placed = match held.map_err(Error::from) {
            Ok(()) if super::gog::in_use(&script) || is_running(self.home) => {
                Err(super::gog::with_what_is_aside(crate::said::close_the_game_first(), into))
            }
            Ok(()) => place(),
            Err(e) => Err(e),
        };
        if placed.is_err() {
            // (Where that fails, what stands in for it starts the one that is there.)
            if carried::let_go(&script).is_ok() {
                let _ = std::fs::remove_file(&next);
            }
            return placed;
        }
        std::fs::rename(&next, &script)?;
        carried::nothing_is_held(&script);
        placed
    }

    /// The script that starts the new version, whose files are in `fresh` until they are in
    /// `into`, and what it says. `None` where nothing starts it, or it is started as it is.
    fn script<'b>(
        &self,
        fresh: &Path,
        into: &Path,
        start: Option<&'b Start>,
    ) -> Result<Option<(&'b Start, PathBuf, String)>> {
        let Some(start) = start else { return Ok(None) };
        let program = into.join(&start.program);
        Ok(match (self.runner, self.os) {
            (Some(runner), _) => {
                std::fs::create_dir_all(self.home.join("prefix"))?; // (not shown)
                let from = program.parent();
                let text = crate::winrun::launcher_text(self.home, runner, &program, &start.words, from, &[]);
                Some((start, crate::winrun::launcher_of(self.home), text))
            }
            (None, Os::Windows) => None,
            (None, _) => {
                may_run(&fresh.join(&start.program))?;
                Some((start, self.home.join(START), start_text(self.home, &program, &start.words)?))
            }
        })
    }

    fn put_in_place(&self, fresh: &Path, into: &Path, brought: Brought, start: Option<&Start>) -> Result<Kept> {
        let before = self.before.and_then(|program| program.strip_prefix(into).ok());
        super::gog::put_in_place_held(fresh, into, brought, &|folder| {
            if folder == fresh {
                return start.map(|start| start.program.clone());
            }
            let known = before.filter(|program| folder.join(program).is_file()).map(Path::to_path_buf);
            known.or_else(|| Some(start_in(folder, self.os, self.id)?.program))
        })
    }

    /// Run the installer that lies in `fresh`, in the game's own Windows. What an older version
    /// has in `into` is not touched by it: the person's saved games may be there.
    fn install(
        &self,
        start: &Start,
        (fresh, brought): (&Path, Brought),
        into: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<(PathBuf, Kept)> {
        let (installer, url) = (fresh.join(&start.program), &self.asset.url);
        let started = crate::winrun::launcher_of(self.home);
        let was = std::fs::read(&started).ok();
        let launcher =
            crate::winrun::install_in(self.home, self.http, self.dirs, url, &installer, self.accepted, progress)?;
        // Where nothing was installed it was the game itself, with an installer's marks. A copy of
        // it alone was put beside its Windows: it is started where its own files are.
        let alone = self.home.join(installer.file_name().unwrap_or_default());
        if crate::winrun::started_by(self.home).as_ref() != Some(&alone) {
            return Ok((launcher, Kept::default()));
        }
        let words: Vec<String> = crate::winrun::launcher_words(self.home).into_iter().skip(2).collect();
        let start = Start { program: start.program.clone(), words };
        let kept = match self.replace((fresh, brought), into, Some(&start)) {
            Ok(kept) => kept,
            Err(e) => {
                // The one from before is there still, and is what is started again.
                if let Some(was) = was {
                    std::fs::write(&started, was)?;
                    let _ = std::fs::remove_file(alone);
                }
                return Err(e);
            }
        };
        let _ = std::fs::remove_file(alone);
        Ok((launcher, kept))
    }
}

fn done(message: &str, file: &Path, store_managed: bool) -> Outcome {
    Outcome {
        message: message.to_string(),
        file: Some(file.to_path_buf()),
        store_managed,
        flatpak_app: None,
        package: None,
        source: None,
    }
}

/// (Between two disks a file cannot be renamed.)
fn move_to(from: &Path, to: &Path) -> Result<()> {
    if std::fs::rename(from, to).is_err() {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

fn may_run(program: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = program;
    Ok(())
}

/// Inside single quotes nothing has a meaning but the quote itself.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// What stands in for the script that starts the game while the new version, which `program`
/// starts, takes the place of the one before: in its place it is once its files are in `fresh` no
/// longer. The lock on the turn is beside `own`.
fn instead(fresh: &Path, program: &Path, own: &Path) -> String {
    let path = |path: &Path| quoted(&path.to_string_lossy());
    let next = format!(
        "[ -d {} ] || [ ! -f {} ] || exec \"$here/{START_NEXT}\" \"$@\"\n", // (not shown)
        path(fresh),
        path(program)
    );
    carried::stand_in(&path(own), &next)
}

/// What starts a game for Linux: from its own folder, where it looks for its files, and with
/// the words its maker wants it told.
fn start_text(home: &Path, program: &Path, words: &[String]) -> Result<String> {
    let path = |path: &Path| path.to_str().map(quoted).ok_or_else(cannot_unpack);
    let words: String = words.iter().map(|word| format!(" {}", quoted(word))).collect();
    Ok(format!(
        "#!/bin/sh\n# Written by Crumpet Market: starts a game from itch.io.\ncd {} || exit 1\nexec {}{words} \"$@\"\n",
        path(program.parent().unwrap_or(home))?,
        path(program)?,
    ))
}

// ---- unpacking ------------------------------------------------------------------------

fn cannot_unpack() -> Error {
    Error::Unsupported("This archive can't be unpacked here. You can download it from the game's page instead.".into())
}

/// The most that is taken out of an archive.
#[derive(Clone, Copy)]
struct Most {
    bytes: u64,
    files: usize,
}

const MOST: Most = Most { bytes: super::gog::MOST_BYTES, files: super::gog::MOST_FILES };

/// Files being taken out of an archive into a folder made anew for them. What an archive says
/// of a file is only its name, what is in it, and that it is a link: never whose it is.
struct Unpacking<'a> {
    fresh: &'a Path,
    /// Made last, when every file is in its place: see `gog::make_links`.
    links: Vec<(PathBuf, String)>,
    /// What files that were: see `carried`.
    brought: Brought,
    written: u64,
    files: usize,
    most: Most,
    progress: &'a mut dyn FnMut(u64, Option<u64>) -> bool,
}

/// Does this name mean something else than a file of that name to Windows: a device ("CON",
/// "com1.txt"), a second stream of a file ("a.txt:b"), or the name without its end ("a.")?
fn means_another(part: &str) -> bool {
    let part = part.to_uppercase();
    let stem = part.split('.').next().unwrap_or_default().trim_end();
    let numbered = |of: &str| stem.strip_prefix(of).is_some_and(|rest| rest.chars().count() == 1);
    part.contains(':')
        || part.ends_with(['.', ' '])
        || matches!(stem, "CON" | "PRN" | "AUX" | "NUL")
        || numbered("COM")
        || numbered("LPT")
}

/// A name that stays in the folder: plain words only, and none that means a device or a
/// second stream of a file to Windows.
fn plain(name: &Path) -> Option<PathBuf> {
    let mut inside = PathBuf::new();
    for part in name.components() {
        match part {
            Component::Normal(part) => {
                if cfg!(windows) && means_another(&part.to_string_lossy()) {
                    return None;
                }
                inside.push(part);
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!inside.as_os_str().is_empty()).then_some(inside)
}

impl Unpacking<'_> {
    /// One more thing from the archive: too many are no game.
    fn count(&mut self) -> Result<()> {
        self.files += 1;
        if self.files > self.most.files {
            return Err(cannot_unpack());
        }
        Ok(())
    }

    fn folder(&mut self, inside: &Path) -> Result<()> {
        Ok(std::fs::create_dir_all(self.fresh.join(inside))?)
    }

    fn file(&mut self, inside: &Path, from: &mut dyn Read, marked: bool) -> Result<()> {
        let dest = self.fresh.join(inside);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&dest)?;
        let mut piece = vec![0u8; 256 * 1024];
        let mut start: Vec<u8> = Vec::new();
        let mut sum = flate2::Crc::new();
        loop {
            let read = from.read(&mut piece).map_err(|_| cannot_unpack())?;
            if read == 0 {
                break;
            }
            if start.len() < 4 {
                start.extend(piece[..read].iter().take(4 - start.len()));
            }
            self.written += read as u64;
            if self.written > self.most.bytes {
                return Err(cannot_unpack());
            }
            out.write_all(&piece[..read])?;
            sum.update(&piece[..read]);
            if !(self.progress)(self.written, None) {
                return Err(Error::Cancelled);
            }
        }
        drop(out);
        self.brought.add(self.fresh, inside, sum.sum())?;
        // Many of these archives are packed on Windows, which has no mark for a program: one
        // is told by how it begins, since a game may start others of its own.
        if marked || start == *b"\x7fELF" || start.starts_with(b"#!") {
            may_run(&dest)?;
        }
        Ok(())
    }

    fn link(&mut self, inside: &Path, to: String) {
        if super::gog::stays_inside(inside, Path::new(&to)) && self.links.len() < super::gog::MOST_LINKS {
            self.links.push((self.fresh.join(inside), to));
        }
    }
}

/// Take an archive (one `source::itch::unpacks` knows the name of) out into `fresh`, and say
/// what files that were.
fn unpack(
    archive: &Path,
    name: &str,
    fresh: &Path,
    most: Most,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Brought> {
    let name = name.to_ascii_lowercase();
    let mut to =
        Unpacking { fresh, links: Vec::new(), brought: Brought::default(), written: 0, files: 0, most, progress };
    let file = std::fs::File::open(archive)?;
    if name.ends_with(".zip") {
        unzip(file, &mut to)?;
    } else {
        let file = std::io::BufReader::new(file);
        let packed: Box<dyn Read> = if name.ends_with("gz") {
            Box::new(flate2::read::MultiGzDecoder::new(file))
        } else if name.ends_with("bz2") {
            // (Several of them one after another, as programs write it that pack on several
            // processors at once, are read as one.)
            Box::new(bzip2::read::MultiBzDecoder::new(file))
        } else {
            // (At most 512 MB kept in mind to unpack with: `xz -9` asks for 64.)
            Box::new(lzma_rust2::XzReader::new_mem_limit(file, true, 512 << 10))
        };
        untar(packed, &mut to)?;
    }
    let links = std::mem::take(&mut to.links);
    super::gog::make_links(fresh, links)?;
    Ok(to.brought)
}

fn unzip(file: std::fs::File, to: &mut Unpacking) -> Result<()> {
    let mut zip = zip::ZipArchive::new(file).map_err(|_| cannot_unpack())?;
    for index in 0..zip.len() {
        to.count()?;
        let mut entry = zip.by_index(index).map_err(|_| cannot_unpack())?;
        // (`enclosed_name` reads a Windows name with its backslashes too. One that begins at the
        // top of the disk it would take for one in the folder: here that is no name.)
        // (Also one that begins with a disk of Windows', "C:".)
        let from_the_top = entry
            .name()
            .is_ok_and(|name| name.starts_with(['/', '\\']) || cfg!(windows) && name.as_bytes().get(1) == Some(&b':'));
        let named = entry.enclosed_name().filter(|_| !from_the_top);
        let Some(inside) = named.and_then(|name| plain(&name)) else { continue };
        let mode = entry.unix_mode();
        if entry.is_dir() {
            to.folder(&inside)?;
        } else if mode.is_some_and(|mode| mode & 0o170000 == 0o120000) {
            let mut leads = String::new();
            if entry.by_ref().take(4096).read_to_string(&mut leads).is_ok() {
                to.link(&inside, leads);
            }
        } else {
            to.file(&inside, &mut entry, mode.is_some_and(|mode| mode & 0o111 != 0))?;
        }
    }
    Ok(())
}

/// Reads for the tar library no more than it was allowed: between two files it keeps what an
/// archive says of the next one's name in memory, however long that is said to be.
struct Measured {
    from: Box<dyn Read>,
    left: Rc<Cell<u64>>,
}

/// Far more than the longest name, and the padding between two files.
const A_NAME: u64 = 1024 * 1024;

impl Read for Measured {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.left.get();
        if left == 0 {
            return Err(std::io::Error::other("too much said of one file")); // (not shown)
        }
        let most = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let read = self.from.read(&mut buf[..most])?;
        self.left.set(left - read as u64);
        Ok(read)
    }
}

fn untar(packed: Box<dyn Read>, to: &mut Unpacking) -> Result<()> {
    let left = Rc::new(Cell::new(A_NAME));
    let mut archive = tar::Archive::new(Measured { from: packed, left: left.clone() });
    // A file that is another one again, under a second name: copied, once all are here.
    let mut again: Vec<(PathBuf, PathBuf)> = Vec::new();
    for entry in archive.entries().map_err(|_| cannot_unpack())? {
        to.count()?;
        let mut entry = entry.map_err(|_| cannot_unpack())?;
        left.set(u64::MAX);
        let kind = entry.header().entry_type();
        let inside = entry.path().ok().and_then(|name| plain(&name));
        let leads = || entry.link_name().ok().flatten().map(|name| name.into_owned());
        match inside {
            Some(inside) if kind.is_dir() => to.folder(&inside)?,
            Some(inside) if kind.is_symlink() => {
                if let Some(leads) = leads().and_then(|to| to.to_str().map(str::to_string)) {
                    to.link(&inside, leads);
                }
            }
            Some(inside) if kind.is_hard_link() => {
                if let Some(first) = leads().and_then(|name| plain(&name)) {
                    again.push((first, inside));
                }
            }
            Some(inside) if kind.is_file() || kind.is_contiguous() => {
                let marked = entry.header().mode().is_ok_and(|mode| mode & 0o111 != 0);
                to.file(&inside, &mut entry, marked)?;
            }
            // (A device, a pipe, a name that leads elsewhere.)
            _ => {}
        }
        // What was left unread of this one is read past on the way to the next.
        std::io::copy(&mut entry, &mut std::io::sink()).map_err(|_| cannot_unpack())?;
        left.set(A_NAME);
    }
    // (No link has been made yet, so none of these is written through one.)
    for (first, second) in again {
        let first = to.fresh.join(first);
        if let Ok(mut file) = std::fs::File::open(&first).and_then(|file| match file.metadata()?.is_file() {
            true => Ok(file),
            false => Err(std::io::ErrorKind::InvalidInput.into()),
        }) {
            if first != to.fresh.join(&second) {
                to.file(&second, &mut file, false)?;
            }
        }
    }
    Ok(())
}

// ---- what starts it -------------------------------------------------------------------

/// What starts a game: a file in its folder, by its place there, and what it is told.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Start {
    program: PathBuf,
    words: Vec<String>,
}

/// Files looked at to find what starts a game, and how deep.
const LOOKED_AT: usize = 20_000;
const DEEPEST: usize = 6;

/// How a file begins, where it is a file of its own (not a link to one).
fn beginning(file: &Path) -> Option<Vec<u8>> {
    if !std::fs::symlink_metadata(file).ok()?.is_file() {
        return None;
    }
    let mut start = Vec::new();
    std::fs::File::open(file).ok()?.take(20).read_to_end(&mut start).ok()?;
    Some(start)
}

/// Can this file be started on this system? The better, the lower; `None` where it cannot.
fn starts(file: &Path, os: Os) -> Option<u8> {
    let start = beginning(file)?;
    let name = file.file_name()?.to_string_lossy().to_ascii_lowercase();
    if os == Os::Windows {
        return (start.starts_with(b"MZ") && name.ends_with(".exe")).then_some(0);
    }
    if start.starts_with(b"#!") {
        return Some(0);
    }
    // A program, for this kind of processor. (`.so` is a part of one.)
    if !start.starts_with(b"\x7fELF") || start.len() < 20 || name.contains(".so") {
        return None;
    }
    if !matches!(u16::from_le_bytes([start[16], start[17]]), 2 | 3) {
        return None;
    }
    match (u16::from_le_bytes([start[18], start[19]]), std::env::consts::ARCH) {
        (62, "x86_64") | (183, "aarch64") | (40, "arm") | (243, "riscv64") | (3, "x86") => Some(1),
        (3, "x86_64") => Some(2),
        _ => None,
    }
}

/// What starts the game in this folder: what its maker calls "play"; else what looks most like
/// it, told what its maker wants it told; else whatever else its maker lists (which may be an
/// editor for its levels).
fn start_in(folder: &Path, os: Os, id: &str) -> Option<Start> {
    let mut said = said_by_its_maker(folder, os);
    if let Some(play) = said.iter().position(|(name, _)| name == "play") {
        return Some(said.swap_remove(play).1);
    }
    let guessed = guess(folder, os, id);
    let listed = said.iter().position(|(_, start)| guessed.as_ref().is_none_or(|guess| guess.program == start.program));
    listed.map(|at| said.swap_remove(at).1).or(guessed)
}

/// What the game's own `.itch.toml` lists that can be started here, each with its name:
/// programs in its folder that fit this system.
fn said_by_its_maker(folder: &Path, os: Os) -> Vec<(String, Start)> {
    let read = || {
        let top = top_of(folder);
        let mut text = String::new();
        let manifest = top.join(".itch.toml"); // (not shown)
        beginning(&manifest)?;
        std::fs::File::open(&manifest).ok()?.take(64 * 1024).read_to_string(&mut text).ok()?;
        Some((top, text))
    };
    let Some((top, text)) = read() else { return Vec::new() };
    let platform = if os == Os::Windows { "windows" } else { "linux" }; // (not shown)
    let ending = if os == Os::Windows { ".exe" } else { "" }; // (not shown)
    let here = |action: &ItchAction| action.platform.is_empty() || action.platform == platform;
    let start = |action: ItchAction| {
        let said = action.path.replace("{{EXT}}", ending); // (not shown)
        let said = said.strip_prefix("./").unwrap_or(&said);
        let program = super::gog::spelled_inside(&top, said)?;
        starts(&program, os)?;
        // (Through no link that is in the way either.)
        let whole = std::fs::canonicalize(folder).ok()?;
        if !std::fs::canonicalize(&program).ok()?.starts_with(whole) {
            return None;
        }
        let program = program.strip_prefix(folder).ok()?.to_path_buf();
        Some((action.name, Start { program, words: action.args.unwrap_or_default() }))
    };
    actions_in(&text).into_iter().filter(here).filter_map(start).collect()
}

/// The folder the game itself is in (see `carried::only_folder`).
fn top_of(folder: &Path) -> PathBuf {
    let mut top = folder.to_path_buf();
    for _ in 0..3 {
        let Some(only) = super::carried::only_folder(&top) else { break };
        top = only;
    }
    top
}

/// One way to start a game, as its maker wrote it down.
#[derive(Debug, Default, PartialEq, Eq)]
struct ItchAction {
    name: String,
    path: String,
    platform: String,
    /// `None` where they could not be read: how it is started is then not known.
    args: Option<Vec<String>>,
}

/// The `[[actions]]` of an `.itch.toml`. Read here, for five words of a file that has a dozen:
/// what is written in a way this does not know is passed over.
fn actions_in(text: &str) -> Vec<ItchAction> {
    let mut found: Vec<ItchAction> = Vec::new();
    let mut in_one = false;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if line.starts_with('[') {
            in_one = line.split('#').next().unwrap_or_default().trim().replace(' ', "") == "[[actions]]"; // (not shown)
            if in_one && found.len() < 50 {
                found.push(ItchAction { args: Some(Vec::new()), ..Default::default() });
            }
            continue;
        }
        let Some((name, value)) = line.split_once('=').filter(|_| in_one && !line.starts_with('#')) else { continue };
        let Some(action) = found.last_mut() else { continue };
        let mut value = value.trim().to_string();
        // A list may go on over several lines.
        while value.starts_with('[') && words_in(&value).is_none() {
            let Some(more) = lines.next().filter(|_| value.len() < 8 * 1024) else { break };
            value.push('\n');
            value.push_str(more);
        }
        let word = || word_at(&value).map(|(word, _)| word).unwrap_or_default();
        match name.trim() {
            "name" => action.name = word(),
            "path" => action.path = word(),
            "platform" => action.platform = word(),
            "args" => action.args = words_in(&value),
            _ => {}
        }
    }
    found.retain(|action| !action.path.is_empty() && action.args.is_some());
    found
}

/// The quoted word `text` begins with, and what comes after it.
fn word_at(text: &str) -> Option<(String, &str)> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut word = String::new();
    let mut letters = text.char_indices().skip(1);
    while let Some((at, c)) = letters.next() {
        match c {
            c if c == quote => return Some((word, &text[at + 1..])),
            '\n' => return None,
            '\\' if quote == '"' => match letters.next()?.1 {
                c @ ('"' | '\\') => word.push(c),
                't' => word.push('\t'),
                _ => return None,
            },
            c if c.is_control() => return None,
            c => word.push(c),
        }
    }
    None
}

/// The words of a list, `["-w", "a b"]`. `None` while it is not closed yet.
fn words_in(text: &str) -> Option<Vec<String>> {
    let mut rest = text.strip_prefix('[')?;
    let mut words = Vec::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        if let Some(comment) = rest.strip_prefix('#') {
            rest = &comment[comment.find('\n')?..];
        } else if rest.starts_with(']') {
            return Some(words);
        } else {
            let (word, after) = word_at(rest)?;
            words.push(word);
            rest = after;
        }
    }
}

/// Programs that come with a game and are not it, by how their names begin or what is in
/// them. File names (not shown).
const NOT_THE_GAME: &[&str] = &[
    "unins",             // (not shown)
    "crashhandler",      // (not shown)
    "crashpad",          // (not shown)
    "crashreport",       // (not shown)
    "crashsender",       // (not shown)
    "createdump",        // (not shown)
    "chrome-sandbox",    // (not shown)
    "notification_help", // (not shown)
    "nacl_helper",       // (not shown)
    "stackwalk",         // (not shown)
    "redist",            // (not shown)
    "dxsetup",           // (not shown)
    "dxwebsetup",        // (not shown)
    "dotnetfx",          // (not shown)
    "oalinst",           // (not shown)
    "xdg-",              // (not shown)
];

/// The one file that looks most like what starts the game: the least deep in its folder, then
/// the one with the game's name, then a script before a program (it is there for a reason),
/// then the largest. `id` is the app's, whose last part is what the game is called on itch.io.
fn guess(folder: &Path, os: Os, id: &str) -> Option<Start> {
    let squashed = |text: &str| text.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
    let game = squashed(id.rsplit('/').next().unwrap_or_default());
    let mut found: Vec<(usize, bool, u8, std::cmp::Reverse<u64>, PathBuf)> = Vec::new();
    let mut looked = 0;
    let mut folders = vec![(folder.to_path_buf(), 0usize)];
    while let Some((here, depth)) = folders.pop() {
        for entry in std::fs::read_dir(&here).into_iter().flatten().flatten() {
            looked += 1;
            if looked > LOOKED_AT {
                break;
            }
            let (path, name) = (entry.path(), entry.file_name().to_string_lossy().to_ascii_lowercase());
            let Ok(kind) = entry.file_type() else { continue };
            // (What a Mac's archive has beside each file, under the same name.)
            if name.starts_with("._") || name == "__macosx" {
                continue;
            }
            if kind.is_dir() && depth < DEEPEST {
                folders.push((path, depth + 1));
                continue;
            }
            if !kind.is_file() || NOT_THE_GAME.iter().any(|not| name.contains(not)) {
                continue;
            }
            let Some(rank) = starts(&path, os) else { continue };
            let stem = name.split('.').next().unwrap_or_default();
            // (A script that sets something up is not the game, and is not run unasked.)
            let sets_up = ["install", "setup", "update", "build", "config"]; // (not shown)
            if os != Os::Windows && rank == 0 && sets_up.iter().any(|word| stem.contains(word)) {
                continue;
            }
            let own = squashed(stem);
            let named = (own.len() >= 3 && game.len() >= 3 && (own.contains(&game) || game.contains(&own)))
                || matches!(stem, "run" | "start" | "launch" | "play" | "game");
            let size = entry.metadata().map_or(0, |meta| meta.len());
            let Ok(inside) = path.strip_prefix(folder) else { continue };
            found.push((depth, !named, rank, std::cmp::Reverse(size), inside.to_path_buf()));
        }
    }
    found.into_iter().min().map(|(.., program)| Start { program, words: Vec::new() })
}

#[cfg(test)]
mod tests;
