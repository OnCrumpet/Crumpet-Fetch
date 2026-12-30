//! What is left of Amazon's games here: forgetting a sign-in.
//!
//! Up to version 0.12 Crumpet signed in to Amazon for the games an account owns, through
//! Nile (GPL-3.0, github.com/imLinguin/nile), a program of its own that speaks to Amazon as
//! the Amazon Games app does. Amazon's terms leave no room for that in an app that earns
//! money, so it is no more: nobody is signed in any longer, nothing is listed or
//! downloaded, and Nile is never fetched. Whoever was signed in still has a key to their
//! account in the keyring, and this device on the account's list of devices.
//! [`forget_amazon`] sees to both.
//!
//! ```text
//! Applications/Amazon/.nile/nile-<version>   the program
//! Applications/Amazon/.nile/data/            what it wrote: the account's list of games,
//!                                            which are here and what is in them
//! Applications/Amazon/.nile/data/SDK/        Amazon's own parts, which some of the games
//!                                            that are here look for when they start
//! Applications/Amazon/<key>/                 a game, on Windows
//! Applications/Windows/<game>/game/          a game, on Linux, beside its Windows
//! ```
//!
//! The games stay, start and can be removed as before. All else of Nile's goes with the
//! sign-in, and Amazon's own parts go with the last of the games ([`game_removed`]).
//!
//! **While Amazon is asked**, Nile has a folder of its own with the sign-in in it. On Linux
//! that is in the session's own place in memory (`$XDG_RUNTIME_DIR`), never on a disk;
//! elsewhere it is one only the person can read. It goes when the run ends.
//!
//! [Read from Nile 1.2.0's source, and that version run on 2026-12-24 with a made-up
//! account: it starts and takes over the sign-in it is given. A real account has never been
//! signed out by it here.]

use crate::install::Dirs;
use crate::side_program::{self, private};
use crumpet_fetch::error::Result;
use crumpet_fetch::library::Library;
use crumpet_fetch::model::same_app;
use crumpet_fetch::turn::{lock_of, Turn};
use crumpet_fetch_accounts::amazon_account::for_nile;
use crumpet_fetch_accounts::secrets::{Keeper, Place, AMAZON};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

/// The version of Nile that was fetched.
const VERSION: &str = "1.2.0";

fn home(dirs: &Dirs) -> PathBuf {
    dirs.applications.join("Amazon").join(".nile")
}

fn data(dirs: &Dirs) -> PathBuf {
    home(dirs).join("data")
}

fn program(dirs: &Dirs) -> PathBuf {
    home(dirs).join(format!("nile-{VERSION}{}", std::env::consts::EXE_SUFFIX)) // (not shown)
}

/// The sign-in window's own folder, in Crumpet's settings folder.
const WINDOW: &str = "amazon-session"; // (not shown)
/// When the first try at forgetting was, in seconds since 1970; in the same folder.
const FIRST_TRY: &str = "amazon-sign-out"; // (not shown)

/// How long Amazon is asked again at each start, from the first time it could not be. Long
/// enough for a journey or a keyring somebody has to be there to open; and a key that can
/// do all that Amazon's own apps can is not kept for longer than that by an app that has no
/// use for it.
const LONGEST: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What came of a sign-in to Amazon that was still kept. It is gone from here either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forgotten {
    /// Amazon said that this device is no longer on the account's list.
    TakenOff,
    /// Amazon could not be told, did not take the key any more, or there was no key to tell
    /// it with. The person can take "Amazon Games" off the list of devices in their account.
    NotTold,
}

/// For every app of Crumpet's at its start, once the settings and the library are read (and
/// `Keeper::fill` has been): forget a sign-in to Amazon, if there was one. `library` is
/// the shared library as read, `file` its path. (Not for a demo, whose library is made up
/// and whose keyring is none.)
///
/// Where nobody ever signed in this looks for four files and is done. Otherwise it goes on in
/// a thread of its own, and waits for nothing: another app that is at it already is left to
/// it. While the key is still there and Nile is too, Amazon is asked to take this device off
/// the account. If Amazon cannot be reached, or the keyring is locked or not there, all stays
/// as it is for a later start, for a week; at the first start after that it is tried once
/// more, and then the key goes regardless. Without Nile, which is not fetched for this, it goes at once.
///
/// `came_to` is called from that thread, and only if there was a sign-in and it is gone.
pub fn forget_amazon(
    dirs: &Dirs,
    file: &Path,
    library: &Library,
    keeper: &Arc<Keeper>,
    came_to: impl FnOnce(Forgotten) + Send + 'static,
) {
    if !signed_in_once(dirs, library) {
        return;
    }
    let (dirs, file, keeper) = (dirs.clone(), file.to_path_buf(), keeper.clone());
    let work = move || {
        if let Some(what) = forget_now(&dirs, &file, &keeper, crumpet_fetch::library::now_unix()) {
            came_to(what);
        }
    };
    let _ = std::thread::Builder::new().name("forget-amazon".into()).spawn(work);
    // (not shown)
}

fn signed_in_once(dirs: &Dirs, library: &Library) -> bool {
    library.amazon.is_some() || something_left(dirs)
}

/// Is anything of a sign-in on the disk? (The key itself is in the keyring, which is not
/// asked at every start for the sake of this.)
fn something_left(dirs: &Dirs) -> bool {
    let lists = ["library.json", "installed.json"].map(|name| data(dirs).join(name));
    let window = dirs.config.join(WINDOW);
    program(dirs).exists() || window.exists() || lists.iter().any(|list| list.exists())
}

/// [`forget_amazon`], at `now`. `None` where nothing came of it: there was no key, or it is
/// left for a later start.
fn forget_now(dirs: &Dirs, file: &Path, keeper: &Keeper, now: u64) -> Option<Forgotten> {
    let first_try = dirs.config.join(FIRST_TRY);
    let turn = Turn::now(&first_try)?;
    // (Another app may have been through with it since this one read the library.)
    let library = std::fs::read(file).ok().and_then(|text| serde_json::from_slice::<Library>(&text).ok());
    if library.as_ref().is_none_or(|library| library.amazon.is_none()) && !something_left(dirs) {
        let _ = std::fs::remove_file(lock_of(&first_try));
        return None;
    }
    let account = library.as_ref().map(|library| library.amazon.is_some());
    let came_to = match keeper.look(AMAZON) {
        // The library has the account, and its key is not to be found. Where only the private
        // file answers, the system's keyring may be back at the next start, with the key.
        Some(None)
            if account != Some(false) && keeper.place() == Place::File && !tried_long_enough(&first_try, now) =>
        {
            return None;
        }
        Some(None) => (account == Some(true)).then_some(Forgotten::NotTold),
        Some(Some(key)) => match tell_amazon(dirs, &key) {
            Told::Done => Some(Forgotten::TakenOff),
            Told::Never => Some(Forgotten::NotTold),
            Told::NotNow if tried_long_enough(&first_try, now) => Some(Forgotten::NotTold),
            Told::NotNow => return None,
        },
        None if tried_long_enough(&first_try, now) => Some(Forgotten::NotTold),
        None => return None,
    };
    // (Where the keyring is locked, it is told at the first start at which it is not.)
    keeper.forget(AMAZON);
    let _ = std::fs::remove_dir_all(dirs.config.join(WINDOW));
    clear_away(dirs);
    clear_niles_own(dirs, games_here(dirs, library.as_ref(), None));
    forget_in_library(file, keeper);
    let _ = std::fs::remove_file(&first_try);
    drop(turn);
    let _ = std::fs::remove_file(lock_of(&first_try));
    came_to
}

/// Has it been tried for as long as it is tried? Notes the first time. One that cannot be
/// noted, or that lies ahead of what the clock says now, would never be long ago: then it is
/// enough at once.
fn tried_long_enough(first_try: &Path, now: u64) -> bool {
    match std::fs::read_to_string(first_try) {
        Ok(first) => match first.trim().parse::<u64>() {
            Ok(first) if first <= now => now - first >= LONGEST.as_secs(),
            _ => true,
        },
        Err(_) => {
            let _ = first_try.parent().map(std::fs::create_dir_all);
            std::fs::write(first_try, now.to_string()).is_err()
        }
    }
}

/// The account's name goes from the shared library, which each app has read and saves again
/// (`Library::joined` has this taken in by all of them). A forgetting the keyring still owes
/// is written there with it, for an app that would not save anything itself.
fn forget_in_library(file: &Path, keeper: &Keeper) {
    let _turn = Turn::wait(file);
    let read = std::fs::read(file).ok().and_then(|text| serde_json::from_slice::<Library>(&text).ok());
    let Some(mut library) = read else { return };
    let owed: Vec<String> = keeper.owed().into_iter().filter(|name| name.ends_with(AMAZON)).collect();
    let new: Vec<String> = owed.into_iter().filter(|name| !library.sign_ins.signed_out.contains(name)).collect();
    if library.amazon.is_none() && new.is_empty() {
        return;
    }
    library.amazon = None;
    library.sign_ins.signed_out.extend(new);
    let _ = library.save(file);
}

/// May a game of Amazon's be here still, but for `gone`, the one just removed? Only a library
/// that was read can say that there is none, and it may be a new one, begun after another
/// was damaged: so what is on the disk counts as well.
fn games_here(dirs: &Dirs, library: Option<&Library>, gone: Option<&str>) -> bool {
    let is_one = |id: &str| id.starts_with("amazon:") && !gone.is_some_and(|gone| same_app(gone, id));
    let Some(library) = library else { return true };
    if library.library.iter().any(|app| is_one(&app.id)) {
        return true;
    }
    let within = |folder: &str| std::fs::read_dir(dirs.applications.join(folder)).into_iter().flatten().flatten();
    // On Windows, each in a folder by its key.
    let by_key =
        |entry: std::fs::DirEntry| entry.path().is_dir() && !entry.file_name().to_string_lossy().starts_with('.');
    // On Linux, one whose launcher tells it where Amazon's parts are.
    let told = |entry: std::fs::DirEntry| {
        let launcher = std::fs::read(crate::winrun::launcher_of(&entry.path())).unwrap_or_default();
        String::from_utf8_lossy(&launcher).contains("AMAZON_GAMES_SDK_PATH=") // (not shown)
    };
    within("Amazon").any(by_key) || within("Windows").any(told)
}

/// An app was removed. After the last of Amazon's games, nothing looks for Amazon's own parts
/// any more, and they go too.
pub(crate) fn game_removed(dirs: &Dirs, library: &Library, id: &str) {
    if !id.starts_with("amazon:") || games_here(dirs, Some(library), Some(id)) {
        return;
    }
    let _ = std::fs::remove_dir_all(data(dirs).join(SDK));
    // (Each only if nothing is left in it: a sign-in may still be waiting to be ended.)
    for folder in [data(dirs), home(dirs), dirs.applications.join("Amazon")] {
        let _ = std::fs::remove_dir(folder);
    }
}

/// All that is Nile's, but for the parts of Amazon's that games look for (while any are here).
fn clear_niles_own(dirs: &Dirs, games_here: bool) {
    for folder in [data(dirs), home(dirs)] {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let (path, name) = (entry.path(), entry.file_name());
            // (A run that is still going, of an older app's, keeps its folder: see `clear_away`.)
            let in_use = name.to_string_lossy().starts_with(ON_DISK) || name.to_string_lossy().starts_with(UNPACKED);
            if path == data(dirs) || in_use || (games_here && name == SDK) {
                continue;
            }
            let _ = match entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                true => std::fs::remove_dir_all(&path),
                false => std::fs::remove_file(&path),
            };
        }
        // (Only if nothing is left in it.)
        let _ = std::fs::remove_dir(&folder);
    }
    let _ = std::fs::remove_dir(dirs.applications.join("Amazon"));
}

/// What Amazon said when it was asked to take this device off the account.
#[derive(Debug, PartialEq, Eq)]
enum Told {
    /// It said that it did.
    Done,
    /// It was not reached, or it said that it could not.
    NotNow,
    /// There is nothing to ask it with: no Nile, or a key that Amazon does not take.
    Never,
}

fn tell_amazon(dirs: &Dirs, key: &str) -> Told {
    let Some(sign_in) = for_nile(key).filter(|_| program(dirs).is_file()) else { return Told::Never };
    let until = std::time::Instant::now() + patience();
    let Ok(room) = Room::open(dirs, &sign_in) else { return Told::NotNow };
    let (mut done, mut refused) = (false, false);
    let mut hear = |line: &str| {
        done |= line.contains("Successfully deregistered"); // (not shown)
                                                            // (Not 408 or 429, which are about the moment and not about the sign-in.)
        refused |= ["400", "401", "403"]
            .iter()
            .any(|code| line.contains(&format!("Failed to refresh the token <Response [{code}]"))); // (not shown)
        Ok(())
    };
    // (Nile says that it is done only once Amazon has said so, and has nothing more to ask it
    // then. So that counts, however Nile itself ends; and without it, nothing does.)
    let _ = room.run(dirs, &["auth", "--logout"], &mut hear, &mut || std::time::Instant::now() < until);
    match (done, refused) {
        (true, _) => Told::Done,
        (_, true) => Told::Never,
        _ => Told::NotNow,
    }
}

/// How long Nile may take to ask.
fn patience() -> Duration {
    #[cfg(test)]
    if let Some(patience) = tests::PATIENCE.get() {
        return patience;
    }
    Duration::from_secs(30)
}

/// The folder one run of Nile has for itself: gone when this is.
struct Room {
    /// Held for as long as the two folders are in use: see [`clear_away`].
    _turns: [Turn; 2],
    /// What Nile is told its settings are in; it makes a `nile` in there.
    folder: PathBuf,
    /// Where it unpacks itself to run: on the disk, since it is some thirty megabytes.
    unpacked: PathBuf,
}

impl Room {
    /// `sign_in` is the person's, as Nile reads it.
    fn open(dirs: &Dirs, sign_in: &str) -> Result<Room> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let own = format!("{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let home = home(dirs);
        std::fs::create_dir_all(&home)?;
        let named = |start: &str| format!("{start}{own}");
        clear_away(dirs);
        let folder = match in_memory() {
            Some(memory) => memory.join(named(IN_MEMORY)),
            None => home.join(named(ON_DISK)),
        };
        let unpacked = home.join(named(UNPACKED));
        let room = Room { _turns: [Turn::wait(&folder), Turn::wait(&unpacked)], folder, unpacked };
        for new in [&room.folder, &room.unpacked] {
            let _ = std::fs::remove_dir_all(new);
            std::fs::create_dir(new)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o700))?;
            }
        }
        std::fs::create_dir(room.own())?;
        private(&room.at("user.json"), sign_in)?;
        // With a folder of this name there, it does not fetch what goes in it.
        std::fs::create_dir(room.at(SDK))?;
        Ok(room)
    }

    fn own(&self) -> PathBuf {
        self.folder.join("nile")
    }

    fn at(&self, name: &str) -> PathBuf {
        self.own().join(name)
    }

    fn run(
        &self,
        dirs: &Dirs,
        words: &[&str],
        line: &mut dyn FnMut(&str) -> Result<()>,
        going: &mut dyn FnMut() -> bool,
    ) -> Result<()> {
        let mut command = Command::new(program(dirs));
        command.args(words).env("NILE_CONFIG_PATH", &self.folder).current_dir(home(dirs));
        command.env("PYTHONUTF8", "1").env("PYTHONUNBUFFERED", "1");
        command.env("TMPDIR", &self.unpacked).env("TEMP", &self.unpacked).env("TMP", &self.unpacked);
        side_program::run(command, &|_| None, line, going).map(|_| ())
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        for folder in [&self.folder, &self.unpacked] {
            let _ = std::fs::remove_dir_all(folder);
            let _ = std::fs::remove_file(lock_of(folder));
        }
    }
}

const IN_MEMORY: &str = "crumpet-amazon-"; // (not shown)
const ON_DISK: &str = "run-"; // (not shown)
const UNPACKED: &str = "unpacked-"; // (not shown)
const SDK: &str = "SDK"; // (not shown)

/// The folder the system keeps in memory for whoever is logged in; `None` where there is
/// none, or others may look into it.
fn in_memory() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let named = std::env::var_os("XDG_RUNTIME_DIR");
        #[cfg(test)]
        let named = tests::MEMORY.with_borrow(|memory| memory.clone()).or(named);
        let folder = PathBuf::from(named?);
        let meta = std::fs::metadata(&folder).ok()?;
        (folder.is_absolute() && meta.mode() & 0o077 == 0).then_some(folder)
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// Clear away what an app that was ended in the middle of a run left behind, the sign-in
/// that run had among it. Whose folder is still in use is told by the lock beside it, which
/// the system lets go of however an app ends. (Where the disk keeps no locks, one untouched for
/// a week is taken for left behind. A Nile that goes on by itself after its app was killed is
/// not told apart from one that has ended: that is wasted work, since every file is looked at.)
fn clear_away(dirs: &Dirs) {
    let home = home(dirs);
    let places = [(in_memory(), IN_MEMORY), (Some(home.clone()), ON_DISK), (Some(home), UNPACKED)];
    for (folder, called) in places.iter().filter_map(|(folder, called)| Some((folder.as_ref()?, called))) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if !entry.file_name().to_string_lossy().starts_with(called) || !entry.path().is_dir() {
                continue;
            }
            let old = || {
                let changed = entry.metadata().and_then(|meta| meta.modified());
                changed.is_ok_and(|when| when.elapsed().is_ok_and(|ago| ago.as_secs() > 7 * 24 * 60 * 60))
            };
            if Turn::now(&entry.path()).is_some_and(|turn| turn.is_held() || old()) {
                let _ = std::fs::remove_dir_all(entry.path());
                let _ = std::fs::remove_file(lock_of(&entry.path()));
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
