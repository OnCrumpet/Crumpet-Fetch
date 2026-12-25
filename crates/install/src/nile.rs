//! Amazon's games, through Nile.
//!
//! Nile (GPL-3.0, github.com/imLinguin/nile) speaks to Amazon as the Amazon Games app
//! does. Crumpet does not contain it: its maker's own release is fetched when the person
//! first signs in to Amazon, checked against a pinned SHA-256, and run as a program of its
//! own, told what to do on its command line and answering in lines of text.
//!
//! ```text
//! Applications/Amazon/.nile/nile-<version>   the program
//! Applications/Amazon/.nile/data/            what is kept of what it wrote: the list of
//!                                            games, which are here and what is in them,
//!                                            and the parts of Amazon's some games ask for
//! Applications/Amazon/<key>/                 a game, on Windows
//! Applications/Windows/<game>/game/          a game, on Linux, beside its Windows
//! ```
//!
//! **The person's sign-in.** Nile keeps it in a file, under a key that is written in another
//! file beside it. Crumpet keeps it in the keyring, and gives Nile a folder of its own for
//! each run, with the sign-in and copies of what else it needs in it. On Linux that folder is
//! in the session's own place in memory (`$XDG_RUNTIME_DIR`), never on a disk; elsewhere it
//! is one only the person can read. The sign-in is taken out of it as soon as a download has
//! begun, and the folder goes when the run ends.
//!
//! The one-time code of the sign-in page is on a command line, where other programs of the
//! same person can see it for a moment, together with what it is good with. It is good once.
//!
//! **What Nile leaves out.** A file it could not fetch is no error to it: it says the game is
//! downloaded all the same. So each run is followed by a look at whether every file on
//! Amazon's list is there at its full size, and anything missing is asked for again. Nile
//! sees to it that each file it fetched is the right one, by its SHA-256, and says where it
//! is not. Of one it could not fetch while an older one lay there it says nothing: so each
//! that is on the list and was not written in that run is read here.
//!
//! **Room.** Nile starts only with room for the whole game, also where most of it is here.
//!
//! [Read from Nile 1.2.0's source, and that version run on 2026-12-24 with a made-up
//! account: it starts, takes over the sign-in it is given, and says how a game is started.
//! Signing in, listing, downloading and starting a real game have not been tried, nor
//! anything on Windows. What a game asks to have installed beside it (`PostInstall`) is not
//! run.]

use crate::install::Dirs;
use crate::side_program::{self, private, Answer, Progress};
use crumpet_fetch::account::{amazon_key_ok, AmazonAccount, AMAZON_PRODUCT};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::turn::{lock_of, Turn};
use crumpet_fetch_accounts::amazon_account::{self, client_id, for_nile, from_nile, name_in, store_name, SignedIn};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The version of Nile that is fetched.
pub const VERSION: &str = "1.2.0";

/// Its program for this computer, and the SHA-256 it must have.
pub fn release() -> Option<(String, &'static str)> {
    let (name, sha256) = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        ("nile_linux_x86_64", "d73519514df9d52c50c6feec629373cc3a0d9504e087b6c7372a8ca8a95e7bfe")
    // (not shown)
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        ("nile_windows_x86_64.exe", "6531790c59f78cea4a8743bf0582d5afda7fb887f5c143391d7339ad0f42ab88")
    // (not shown)
    } else {
        return None;
    };
    Some((format!("https://github.com/imLinguin/nile/releases/download/v{VERSION}/{name}"), sha256))
    // (not shown)
}

pub fn home(dirs: &Dirs) -> PathBuf {
    dirs.applications.join("Amazon").join(".nile")
}

fn data(dirs: &Dirs) -> PathBuf {
    home(dirs).join("data")
}

fn program(dirs: &Dirs) -> PathBuf {
    home(dirs).join(format!("nile-{VERSION}{}", std::env::consts::EXE_SUFFIX)) // (not shown)
}

/// What Nile writes, in its own spelling: as it asks Amazon to take this device on, once it
/// has kept the key, and where a game does not fit.
const REGISTERS: &str = "Registerring a device"; // (not shown)
const WRITTEN_DOWN: &str = "Written data to the config"; // (not shown)
const NO_ROOM: &str = "Not enough space available"; // (not shown)

/// For the log: see [`keep_parts`].
const NO_PROGRAM: &str = "one of them is no program for Windows"; // (not shown)

/// Fetch Nile unless it is here.
pub fn fetch(http: &dyn Http, dirs: &Dirs, progress: Progress) -> Result<PathBuf> {
    let (url, sha256) =
        release().ok_or_else(|| Error::Unsupported("Amazon's games cannot be downloaded on this system.".into()))?;
    side_program::fetch(http, &program(dirs), "nile-", &url, sha256, progress) // (not shown)
}

/// A turn at what is kept in [`data`], which several of Crumpet's apps may use.
fn turn(dirs: &Dirs) -> Result<Turn> {
    std::fs::create_dir_all(data(dirs))?;
    Ok(Turn::wait(&data(dirs).join("nile")))
}

/// Replace a file whole, so that nobody reads half of one.
fn put(file: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut part = file.file_name().unwrap_or_default().to_os_string();
    part.push(".part");
    let part = file.with_file_name(part);
    std::fs::write(&part, bytes)?;
    Ok(std::fs::rename(&part, file)?)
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
    /// `kept` is the person's sign-in, for a run that needs it.
    fn open(dirs: &Dirs, kept: Option<&str>) -> Result<Room> {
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
        if let Some(kept) = kept {
            private(&room.at("user.json"), &for_nile(kept).ok_or_else(crate::said::sign_in_to_amazon_again)?)?;
        }
        for name in ["library.json", "installed.json"] {
            let _ = std::fs::copy(data(dirs).join(name), room.at(name));
        }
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

    fn json(&self, name: &str) -> Option<Value> {
        serde_json::from_str(&std::fs::read_to_string(self.at(name)).ok()?).ok()
    }

    /// Take the sign-in out: Nile has read what it needs of it.
    fn take_sign_in(&self) {
        for entry in std::fs::read_dir(self.own()).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".enc") || matches!(name.as_str(), "user.json" | "current_user.json") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    fn run(
        &self,
        dirs: &Dirs,
        words: &[&str],
        line: &mut dyn FnMut(&str) -> Result<()>,
        going: &mut dyn FnMut() -> bool,
    ) -> Result<Answer> {
        let mut command = Command::new(program(dirs));
        command.args(words).env("NILE_CONFIG_PATH", &self.folder).current_dir(home(dirs));
        command.env("PYTHONUTF8", "1").env("PYTHONUNBUFFERED", "1");
        command.env("TMPDIR", &self.unpacked).env("TEMP", &self.unpacked).env("TMP", &self.unpacked);
        let mut refused = false;
        let answer = side_program::run(
            command,
            &error_in,
            &mut |said| {
                // (Not 408 or 429, which are about the moment and not about the sign-in.)
                refused |= ["400", "401", "403"]
                    .iter()
                    .any(|code| said.contains(&format!("Failed to refresh the token <Response [{code}]"))); // (not shown)
                line(said)
            },
            going,
        )?;
        if refused {
            return Err(crate::said::sign_in_to_amazon_again());
        }
        Ok(answer)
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
        let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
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
pub fn clear_away(dirs: &Dirs) {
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

/// What it calls an error, from a line of its log: `ERROR [DOWNLOAD]:\t …`. Never with an
/// address in it, which could carry a key.
fn error_in(line: &str) -> Option<String> {
    let (_, said) = line.strip_prefix("ERROR [")?.split_once("]:")?;
    let said: Vec<&str> =
        said.split_whitespace().filter(|word| !word.contains("://") && !word.contains("url")).collect();
    Some(said.join(" ").chars().take(300).collect())
}

fn quiet() -> impl FnMut(&str) -> Result<()> {
    |_| Ok(())
}

fn well(answer: Answer) -> Result<String> {
    answer.well("Amazon's games could not be reached.", "Nile") // (the second not shown)
}

/// Sign in with what Amazon's page ended with. Answered are what to keep in the keyring,
/// and what the account owns.
pub fn sign_in(
    http: &dyn Http,
    dirs: &Dirs,
    said: &SignedIn,
    going: &mut dyn FnMut() -> bool,
) -> Result<(String, AmazonAccount)> {
    let mut going = || !CLOSING.load(std::sync::atomic::Ordering::SeqCst) && going();
    fetch(http, dirs, &mut |_, _| going())?;
    // (Until the key is with whoever asked, or Amazon was told that nobody has it.)
    let _telling = Telling::new();
    let room = Room::open(dirs, None)?;
    // (Another account's list is no part of this one's.)
    let _ = std::fs::remove_file(room.at("library.json"));
    let client = client_id(&said.serial);
    let words = [
        "register",
        "--code",
        &said.code,
        "--client-id",
        &client,
        "--code-verifier",
        &said.verifier,
        "--serial",
        &said.serial,
    ];
    // Between asking Amazon and having written down what it answered, it is not stopped: the
    // device would be on the account's list, and nobody would have the key to take it off.
    let asking = std::cell::Cell::new(None::<std::time::Instant>);
    let mut hear = |line: &str| {
        if line.contains(REGISTERS) {
            asking.set(Some(std::time::Instant::now()));
        } else if line.contains(WRITTEN_DOWN) {
            asking.set(None);
        }
        Ok(())
    };
    let mut on = || asking.get().is_some_and(|since| since.elapsed().as_secs() < 30) || going();
    // (What it prints when Amazon refuses is Amazon's whole answer, and goes nowhere.)
    let ended = room.run(dirs, &words, &mut hear, &mut on);
    let kept = std::fs::read_to_string(room.at("current_user.json")).ok().and_then(|current| {
        let stored = std::fs::read(room.at(&store_name(&current)?)).ok()?;
        from_nile(&current, &stored)
    });
    if let Err(e) = ended {
        // Stopped while it read the account's list, which it does before it ends.
        drop(room);
        return Err(match kept {
            Some(kept) => none_of_the_accounts(dirs, &kept, e),
            None => e,
        });
    }
    let kept = kept.ok_or_else(|| Error::NotFound("Amazon did not know that sign-in. Try signing in again.".into()))?;
    drop(room);
    match library(http, dirs, &kept, &mut going) {
        Ok(account) if going() => Ok((kept, account)),
        Ok(_) => Err(none_of_the_accounts(dirs, &kept, Error::Cancelled)),
        Err(e) => Err(none_of_the_accounts(dirs, &kept, e)),
    }
}

/// A sign-in came to nothing after Amazon took this device on. Nobody will have its key:
/// Amazon is told, or the device would stay in the account's list of them. Where that cannot
/// be, the person has to know, also if they stopped it: that comes before `why` it failed.
fn none_of_the_accounts(dirs: &Dirs, kept: &str, why: Error) -> Error {
    match signed_out(dirs, Some(kept)) {
        true => why,
        false => still_on_the_list(),
    }
}

/// That sign-in, where Amazon could not be told. (Shown after "Could not sign in to Amazon:".)
pub fn still_on_the_list() -> Error {
    Error::NotFound(
        "This device is on your account's list all the same, since Amazon could not be told. Remove \"Amazon Games\" from the devices in your Amazon account."
            .into(),
    )
}

/// What the account owns now.
pub fn library(http: &dyn Http, dirs: &Dirs, kept: &str, going: &mut dyn FnMut() -> bool) -> Result<AmazonAccount> {
    fetch(http, dirs, &mut |_, _| going())?;
    let room = Room::open(dirs, Some(kept))?;
    let _ = std::fs::remove_file(room.at("library.json"));
    well(room.run(dirs, &["library", "sync", "--force"], &mut quiet(), going)?)?;
    let list = std::fs::read_to_string(room.at("library.json"))?;
    let owned = amazon_account::owned(&list)?;
    let _turn = turn(dirs)?;
    put(&data(dirs).join("library.json"), list.as_bytes())?;
    Ok(AmazonAccount { name: name_in(kept), owned })
}

/// Signed out: this device is taken off the account's list of them, where Amazon can be
/// reached (answers whether it was), and nothing of the account is left with Nile. The games
/// stay. (The keyring's own entry is for whoever called to forget.)
pub fn signed_out(dirs: &Dirs, kept: Option<&str>) -> bool {
    let _telling = Telling::new();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let taken_off = kept.filter(|_| program(dirs).is_file()).is_some_and(|kept| {
        let Ok(room) = Room::open(dirs, Some(kept)) else { return false };
        let mut done = false;
        let mut hear = |line: &str| {
            done |= line.contains("Successfully deregistered"); // (not shown)
            Ok(())
        };
        let ended = room.run(dirs, &["auth", "--logout"], &mut hear, &mut || std::time::Instant::now() < until);
        ended.is_ok() && done
    });
    clear_away(dirs);
    let _turn = turn(dirs);
    let _ = std::fs::remove_file(data(dirs).join("library.json"));
    taken_off
}

/// How many are telling Amazon that this device is none of the account's any more.
static TELLING: std::sync::Mutex<usize> = std::sync::Mutex::new(0);
static TOLD: std::sync::Condvar = std::sync::Condvar::new();

struct Telling;

impl Telling {
    fn new() -> Telling {
        *TELLING.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        Telling
    }
}

impl Drop for Telling {
    fn drop(&mut self) {
        *TELLING.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        TOLD.notify_all();
    }
}

/// An app is being closed: a sign-in under way is one that was stopped.
static CLOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// For an app that has closed its window: wait until Amazon has been told of a sign-out, or
/// of a sign-in that is stopped by this, which nobody could tell it later; but no longer
/// than telling it may take. Where there is something to wait for, `meanwhile` is called
/// first: the app no longer answers, and is not to be taken for one that is running.
pub fn closing(meanwhile: impl FnOnce()) {
    CLOSING.store(true, std::sync::atomic::Ordering::SeqCst);
    if *TELLING.lock().unwrap_or_else(|e| e.into_inner()) > 0 {
        meanwhile();
        until_told(std::time::Duration::from_secs(65));
    }
}

/// Says whether everything was told within `patience`.
fn until_told(patience: std::time::Duration) -> bool {
    let telling = TELLING.lock().unwrap_or_else(|e| e.into_inner());
    match TOLD.wait_timeout_while(telling, patience, |many| *many > 0) {
        Ok((_, late)) => !late.timed_out(),
        Err(_) => false,
    }
}

/// A game Nile has put on this device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Here {
    pub folder: PathBuf,
    pub program: PathBuf,
    /// The folder it is started from.
    pub from: PathBuf,
    /// What the game is told each time it starts.
    pub words: Vec<String>,
    /// What some games look for around them: the number and name they are owned under, and
    /// where Amazon's own parts are.
    pub around: Vec<(String, String)>,
}

/// Whichever is written, that file or folder is meant: Windows makes no difference between
/// big and small letters, and the games were made there. Plain names only, so that it stays
/// in the folder.
fn within(folder: &Path, said: &str) -> Option<PathBuf> {
    let mut at = folder.to_path_buf();
    for part in said.split(['\\', '/']).filter(|part| !part.is_empty() && *part != ".") {
        if part == ".." || part.contains(':') {
            return None;
        }
        let exact = at.join(part);
        at = if exact.exists() {
            exact
        } else {
            let names = std::fs::read_dir(&at).ok()?.flatten().map(|entry| entry.file_name());
            at.join(names.into_iter().find(|name| name.to_string_lossy().eq_ignore_ascii_case(part))?)
        };
    }
    Some(at)
}

/// How a game that is here is started, as Nile reads it from the game's own `fuel.json`.
fn how_to_start(dirs: &Dirs, room: &Room, product: &str, folder: &Path, name: &str) -> Result<Here> {
    let unknown = || Error::Unsupported("The game was downloaded, but what starts it was not found.".into());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let words = ["launch", product, "--json", "--no-wine"];
    let answer = room.run(dirs, &words, &mut quiet(), &mut || std::time::Instant::now() < until)?;
    let said: Value =
        answer.out.lines().rev().find_map(|line| serde_json::from_str(line.trim()).ok()).ok_or_else(unknown)?;
    let command = said["command"]["instruction"].as_str().ok_or_else(unknown)?;
    let inside = command.strip_prefix(&folder.display().to_string()).ok_or_else(unknown)?;
    let program = within(folder, inside).filter(|program| program.is_file()).ok_or_else(unknown)?;
    let from = std::fs::read_to_string(folder.join("fuel.json"))
        .ok()
        .and_then(|text| started_from(&text))
        .and_then(|said| within(folder, &said))
        .filter(|from| from.is_dir())
        .unwrap_or_else(|| folder.to_path_buf());
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let words = list(&said["command"]["arguments"]);
    let sdk = data(dirs).join(SDK).join("Amazon Games Services"); // (not shown)
    let told = |name: &str| said["env"][name].as_str().unwrap_or_default().to_string();
    let around = [
        ("FUEL_DIR", sdk.join("Legacy").display().to_string()),
        ("AMAZON_GAMES_SDK_PATH", sdk.join("AmazonGamesSDK").display().to_string()),
        ("AMAZON_GAMES_FUEL_ENTITLEMENT_ID", told("AMAZON_GAMES_FUEL_ENTITLEMENT_ID")),
        ("AMAZON_GAMES_FUEL_PRODUCT_SKU", told("AMAZON_GAMES_FUEL_PRODUCT_SKU")),
        ("AMAZON_GAMES_FUEL_DISPLAY_NAME", name.to_string()),
    ];
    Ok(Here {
        folder: folder.to_path_buf(),
        program,
        from,
        words: words.iter().filter_map(|word| word.as_str().map(str::to_string)).collect(),
        around: around.into_iter().map(|(name, value)| (name.to_string(), value)).collect(),
    })
}

/// The folder a game says it is to be started from, where it says one. (`fuel.json` may have
/// remarks and stray commas in it, which Nile leaves out of what it answers: so this one
/// thing is looked for by its name.)
fn started_from(fuel: &str) -> Option<String> {
    let (_, rest) = fuel.split_once("\"WorkingSubdirOverride\"")?;
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let text = serde_json::Deserializer::from_str(rest).into_iter::<String>().next()?.ok()?;
    (!text.trim().is_empty()).then_some(text)
}

/// How far a download is, from a line of its log: "= Progress: 12.50 1000/8000, Running …".
fn how_far(line: &str) -> Option<(u64, u64)> {
    let (_, rest) = line.split_once("= Progress: ")?;
    let (done, whole) = rest.split_whitespace().nth(1)?.trim_end_matches(',').split_once('/')?;
    let (done, whole) = (done.parse::<u64>().ok()?, whole.parse::<u64>().ok()?);
    Some((done.min(whole), whole))
}

/// Download a game the account owns into `folder`, or bring it up to date there. One that
/// was stopped goes on from the files that had come.
pub fn download(
    http: &dyn Http,
    dirs: &Dirs,
    kept: &str,
    key: &str,
    folder: &Path,
    progress: Progress,
) -> Result<Here> {
    let not_one = || Error::Unsupported("That is not a game from an Amazon library.".into());
    if !amazon_key_ok(key) {
        return Err(not_one());
    }
    fetch(http, dirs, progress)?;
    let product = format!("{AMAZON_PRODUCT}{key}");
    let into = folder
        .to_str()
        .ok_or_else(|| Error::Unsupported("The folder for the game has a name that cannot be used.".into()))?;
    std::fs::create_dir_all(folder)?;
    std::fs::create_dir_all(data(dirs))?;
    // (Two at once would write the same files.)
    let _alone = Turn::now(&data(dirs).join(format!("game-{key}"))).ok_or_else(crate::said::already_downloading)?; // (not shown)
    if !data(dirs).join("library.json").is_file() {
        library(http, dirs, kept, &mut || progress(0, None))?;
    }
    let what_is_in_it = format!("manifests/{product}.raw"); // (not shown)
    let noted = noted_at(dirs, &product).is_some_and(|at| at == folder);
    const ROUNDS: usize = 3;
    // The files known to be the ones on the list.
    let mut right = std::collections::HashSet::new();
    // (An update that did not come to its end has changed some of what was here.)
    let begun_before = data(dirs).join(format!("manifests/{product}.begun")); // (not shown)
    let was = if noted && !begun_before.exists() { std::fs::read(data(dirs).join(&what_is_in_it)).ok() } else { None };
    let was = was.and_then(|list| files_in(&list)).unwrap_or_default();
    put(&begun_before, b"")?;
    for round in 1..=ROUNDS {
        let begun = std::time::SystemTime::now();
        let some_here = std::fs::read_dir(folder)?.next().is_some();
        let room = Room::open(dirs, Some(kept))?;
        std::fs::create_dir(room.at("manifests"))?;
        if noted && round == 1 {
            // What is here already: only what changed since is fetched.
            let _ = std::fs::copy(data(dirs).join(&what_is_in_it), room.at(&what_is_in_it));
        } else {
            // Nothing is taken for granted: each file that is here is looked at again.
            let _ = std::fs::remove_file(room.at("installed.json"));
        }
        // Amazon's own parts, which some games ask for, the first time.
        let parts = !data(dirs).join(SDK).is_dir() && std::fs::remove_dir(room.at(SDK)).is_ok();
        let mut parts_failed = false;
        let news = std::cell::Cell::new((0u64, None));
        let answer = room.run(
            dirs,
            &["install", &product, "--path", into],
            &mut |line| {
                parts_failed |= line.contains("error getting sdk"); // (not shown)
                if let Some((done, whole)) = how_far(line) {
                    if news.get().1.is_none() {
                        room.take_sign_in();
                    }
                    news.set((done, Some(whole)));
                }
                Ok(())
            },
            &mut || {
                let (done, whole) = news.get();
                progress(done, whole)
            },
        )?;
        if parts && !parts_failed && room.at(SDK).is_dir() {
            if let Err(e) = keep_parts(dirs, &room.at(SDK)) {
                crate::install::journal::note(format!("Amazon's own parts for games were left out: {e}"));
            }
        }
        if answer.wrong.contains(NO_ROOM) {
            // (A game that is installed is not to be deleted for want of room to update it.)
            return Err(match some_here && !noted {
                true => crate::said::no_room_to_go_on(into),
                false => crate::said::no_room_for_game(),
            });
        }
        // (It ends well also after some errors.)
        let ended_well = answer.ended_well && answer.wrong.is_empty();
        let wrong_ones = answer.out.lines().any(|line| line.starts_with("Checksum error")); // (not shown)
        well(Answer { ended_well, ..answer })?;
        let list = std::fs::read(room.at(&what_is_in_it))?;
        let files = files_in(&list)
            .ok_or_else(|| Error::Parse("Amazon's list of the game's files could not be read.".into()))?;
        if round == 1 {
            // What did not change since the last time was not asked for, and is not read again.
            let same = files.iter().filter(|file| was.contains(file)).cloned();
            right.extend(same);
        }
        let mut whole = true;
        for file in &files {
            let Some(at) = here_whole(folder, file) else {
                right.remove(file);
                whole = false;
                continue;
            };
            // Written in this run: Nile has read it, and found nothing wrong with any.
            let fetched = !wrong_ones && at.metadata()?.modified().is_ok_and(|when| when >= begun);
            if !right.contains(file) && (fetched || is_right(&at, file, &mut || progress(0, None))?) {
                right.insert(file.clone());
            }
            whole &= right.contains(file);
        }
        if whole {
            let here = how_to_start(dirs, &room, &product, folder, &name_in(kept))?;
            let _turn = turn(dirs)?;
            put(&data(dirs).join(&what_is_in_it), &list)?;
            note_installed(dirs, &product, room.json("installed.json"))?;
            let _ = std::fs::remove_file(&begun_before);
            return Ok(here);
        }
        crate::install::journal::note(format!("Some files did not arrive (round {round} of {ROUNDS})."));
        // (not shown)
    }
    Err(crumpet_fetch::told::Told::new("Some of the game's files did not arrive.")
        .detail("Trying again goes on from what is already here.")
        .action(crumpet_fetch::told::Action::TryAgain)
        .into())
}

/// Where a file of the list is, if it is here at its full size.
fn here_whole(folder: &Path, file: &Listed) -> Option<PathBuf> {
    let at = within(folder, &file.name)?;
    let meta = at.metadata().ok()?;
    (meta.is_file() && meta.len() == file.size).then_some(at)
}

/// Is it the one on the list, by what is in it?
fn is_right(at: &Path, file: &Listed, going: &mut dyn FnMut() -> bool) -> Result<bool> {
    use sha2::Digest;
    use std::io::Read;
    let Some(wanted) = &file.sha256 else { return Ok(true) };
    let mut from = std::fs::File::open(at)?;
    let mut sum = sha2::Sha256::new();
    let mut some = vec![0u8; 1 << 20];
    loop {
        let read = from.read(&mut some)?;
        if read == 0 {
            return Ok(sum.finalize().as_slice() == wanted.as_slice());
        }
        sum.update(&some[..read]);
        if !going() {
            return Err(Error::Cancelled);
        }
    }
}

/// Move Amazon's own parts from a run's folder to where they stay. (Copied: the two are
/// seldom on the same disk.)
fn keep_parts(dirs: &Dirs, from: &Path) -> Result<()> {
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let (entry, kind) = {
                let entry = entry?;
                let kind = entry.file_type()?;
                (entry, kind)
            };
            let there = to.join(entry.file_name());
            if kind.is_dir() {
                copy(&entry.path(), &there)?;
            } else if kind.is_file() {
                // Nile keeps whatever it was answered, a page that says "not now" as well.
                let mut start = [0u8; 2];
                std::io::Read::read_exact(&mut std::fs::File::open(entry.path())?, &mut start)?;
                if &start != b"MZ" {
                    return Err(std::io::Error::other(NO_PROGRAM));
                }
                std::fs::copy(entry.path(), &there)?;
            }
        }
        Ok(())
    }
    let _turn = turn(dirs)?;
    let part = data(dirs).join("SDK.part");
    let _ = std::fs::remove_dir_all(&part);
    copy(from, &part)?;
    std::fs::rename(&part, data(dirs).join(SDK))?;
    Ok(())
}

fn installed(dirs: &Dirs) -> Vec<Value> {
    let read = std::fs::read_to_string(data(dirs).join("installed.json")).ok();
    read.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// The folder a game was put into, if it is still there.
fn noted_at(dirs: &Dirs, product: &str) -> Option<PathBuf> {
    let all = installed(dirs);
    let path = PathBuf::from(all.iter().find(|game| game["id"] == product)?["path"].as_str()?);
    path.is_dir().then_some(path)
}

/// Take over what Nile noted of one game, and forget those whose folder is gone.
fn note_installed(dirs: &Dirs, product: &str, said: Option<Value>) -> Result<()> {
    let mut all = installed(dirs);
    all.retain(|game| game["id"] != product && game["path"].as_str().is_some_and(|at| Path::new(at).is_dir()));
    let new = said.as_ref().and_then(Value::as_array).into_iter().flatten().find(|game| game["id"] == product);
    all.extend(new.cloned());
    put(&data(dirs).join("installed.json"), json!(all).to_string().as_bytes())
}

/// A file on Amazon's list of what a game is made of.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Listed {
    name: String,
    size: u64,
    /// `None` where Amazon gives a sum of another kind, which neither Nile nor this reads:
    /// only its size is known then. [Never seen.]
    sha256: Option<Vec<u8>>,
}

/// The files of a game, how large each is and its SHA-256, from Amazon's list of them: a short heading,
/// then the list itself, packed (LZMA) or not, both as Protocol Buffers. (Nile has seen to
/// it that Amazon signed it.)
fn files_in(list: &[u8]) -> Option<Vec<Listed>> {
    let length = u32::from_be_bytes(list.get(..4)?.try_into().ok()?) as usize;
    let heading = list.get(4..4usize.checked_add(length)?)?;
    let rest = list.get(4 + length..)?;
    let packed = parts_of(heading)?
        .iter()
        .find(|(number, _)| *number == 1)
        .and_then(|(_, part)| parts_of(part.bytes()?))
        .is_some_and(|parts| parts.iter().any(|(number, part)| *number == 1 && part.number() == Some(1)));
    let whole = if packed { unpack(rest)? } else { rest.to_vec() };
    let all = parts_of(&whole)?;
    // (Nile fetches the first package of a list, and no list with a second is known.)
    let package = all.iter().find(|(number, _)| *number == 1)?.1.bytes()?;
    let mut files = Vec::new();
    for (_, file) in parts_of(package)?.iter().filter(|(number, _)| *number == 2) {
        let parts = parts_of(file.bytes()?)?;
        let part = |wanted: u64| parts.iter().find(|(number, _)| *number == wanted).map(|(_, part)| part);
        let name = String::from_utf8(part(1)?.bytes()?.to_vec()).ok()?;
        let sum = part(5).and_then(Part::bytes).and_then(parts_of).unwrap_or_default();
        let kind = sum.iter().find(|(number, _)| *number == 1).and_then(|(_, part)| part.number()).unwrap_or(0);
        let sum = sum.iter().find(|(number, _)| *number == 2).and_then(|(_, part)| part.bytes());
        // (An empty file's size is left out.)
        files.push(Listed {
            name,
            size: part(3).and_then(Part::number).unwrap_or(0),
            sha256: sum.filter(|sum| kind == 0 && sum.len() == 32).map(<[u8]>::to_vec),
        });
    }
    Some(files)
}

/// Unpack LZMA, in either of the two kinds of file it comes in. No list of files is over 256 MB.
fn unpack(packed: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    const MOST: u64 = 256 << 20;
    let mut whole = Vec::new();
    if packed.starts_with(b"\xfd7zXZ\0") {
        lzma_rust2::XzReader::new(packed, true).take(MOST).read_to_end(&mut whole).ok()?;
    } else {
        lzma_rust2::LzmaReader::new_mem_limit(packed, 512 << 10, None).ok()?.take(MOST).read_to_end(&mut whole).ok()?;
    }
    Some(whole)
}

/// One field of a Protocol Buffers message.
enum Part<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

impl<'a> Part<'a> {
    fn number(&self) -> Option<u64> {
        if let Part::Number(number) = self {
            Some(*number)
        } else {
            None
        }
    }
    fn bytes(&self) -> Option<&'a [u8]> {
        if let Part::Bytes(bytes) = self {
            Some(bytes)
        } else {
            None
        }
    }
}

/// The fields of a message, each with its number; `None` for what is no message.
fn parts_of(mut message: &[u8]) -> Option<Vec<(u64, Part<'_>)>> {
    fn number(from: &mut &[u8]) -> Option<u64> {
        let mut value = 0u64;
        for at in 0..10 {
            let (byte, rest) = from.split_first()?;
            *from = rest;
            value |= u64::from(byte & 0x7f).checked_shl(at * 7)?;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
    let mut parts = Vec::new();
    while !message.is_empty() {
        let tag = number(&mut message)?;
        let length = match tag & 7 {
            0 => {
                parts.push((tag >> 3, Part::Number(number(&mut message)?)));
                continue;
            }
            1 => 8,
            2 => usize::try_from(number(&mut message)?).ok()?,
            5 => 4,
            _ => return None,
        };
        let (bytes, rest) = message.split_at_checked(length)?;
        parts.push((tag >> 3, Part::Bytes(bytes)));
        message = rest;
    }
    Some(parts)
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) mod tests;
