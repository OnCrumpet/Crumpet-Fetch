//! Against a stand-in for Nile: a short Python program that says the same lines as version
//! 1.2.0's source does. [On Windows, which starts no such script, only what does not run Nile
//! is tried.]

use super::*;
use crumpet_fetch::error::Error;
use crumpet_fetch_accounts::secrets::{FileVault, Place, Vault};
use std::sync::Mutex;

thread_local! {
    /// Stands for `$XDG_RUNTIME_DIR`, in this test alone.
    pub(super) static MEMORY: std::cell::RefCell<Option<std::ffi::OsString>> = const { std::cell::RefCell::new(None) };
    /// How long Nile may take, in this test alone.
    pub(super) static PATIENCE: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

const KEPT: &str = r#"{"key":"Atnr|made-up","name":"Ada","serial":"0A1B","user":"amzn1.account.MADEUP"}"#;

#[cfg(unix)]
const STAND_IN: &str = r#"#!/usr/bin/env python3
import json, os, sys
own = os.path.join(os.environ["NILE_CONFIG_PATH"], "nile")
root = os.path.join(os.getcwd(), "..", "..", "..")
def told(name): return os.path.exists(os.path.join(root, name))
def log(text): print(text, file=sys.stderr, flush=True)
who = json.load(open(os.path.join(own, "user.json")))["tokens"]["bearer"]["refresh_token"]
with open(os.path.join(root, "asked"), "a") as asked:
    asked.write(" ".join(sys.argv[1:]) + " " + who + " in " + own + "\n")
if who.startswith("refused "):
    log("ERROR [AUTH_MANAGER]:\t Failed to refresh the token <Response [" + who.split()[1] + "]>")
    sys.exit(1)
if who == "hangs":
    import time
    time.sleep(300)
if told("away"):
    log("ERROR [AUTH_MANAGER]:\t Failed to deregister a device")
else:
    log("INFO [AUTH_MANAGER]:\t Successfully deregistered a device")
if who == "stumbles":
    sys.exit(1)
"#;

/// A keyring in memory, which may be locked.
#[derive(Default)]
struct Keyring {
    kept: Mutex<Option<String>>,
    locked: std::sync::atomic::AtomicBool,
}

impl Keyring {
    fn open(&self) -> Result<()> {
        match self.locked.load(std::sync::atomic::Ordering::SeqCst) {
            true => Err(Error::Unsupported("locked".into())),
            false => Ok(()),
        }
    }
}

impl Vault for Keyring {
    fn place(&self) -> Place {
        Place::Keyring
    }
    fn get(&self, _: &str) -> Result<Option<String>> {
        self.open().map(|_| self.kept.lock().unwrap().clone())
    }
    fn set(&self, _: &str, value: &str) -> Result<()> {
        self.open().map(|_| *self.kept.lock().unwrap() = Some(value.to_string()))
    }
    fn forget(&self, _: &str) -> Result<()> {
        self.open().map(|_| *self.kept.lock().unwrap() = None)
    }
}

/// A device somebody signed in to Amazon on with an earlier version, and installed a game.
struct Device {
    dirs: Dirs,
    root: PathBuf,
    file: PathBuf,
    keyring: Arc<Keyring>,
    keeper: Arc<Keeper>,
}

pub(crate) fn dirs_for(name: &str) -> Dirs {
    let root = std::env::temp_dir().join(format!("crumpet-nile-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    Dirs {
        downloads: root.join("downloads"),
        applications: root.join("apps with a space"),
        menu: root.join("menu"),
        flatpak: root.join("flatpak"),
        elevate: root.join("pkexec"),
        terminal: None,
        flatpak_roots: vec![],
        programs: vec![],
        cache: root.join("cache"),
        config: root.join("config"),
        desktop: None,
    }
}

/// Nile is there, but cannot be run: see [`with_nile`].
fn device(name: &str) -> Device {
    let dirs = dirs_for(name);
    let root = dirs.applications.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(data(&dirs).join("SDK/Amazon Games Services")).unwrap();
    std::fs::create_dir_all(data(&dirs).join("manifests")).unwrap();
    for list in ["library.json", "installed.json", "manifests/amzn1.adg.product.0a1b-2c.raw"] {
        std::fs::write(data(&dirs).join(list), "[]").unwrap();
    }
    std::fs::write(program(&dirs), "").unwrap();
    std::fs::create_dir_all(dirs.config.join(WINDOW)).unwrap();
    let file = dirs.config.join("library.json");
    // As version 0.12 wrote it.
    let library = serde_json::json!({
        "amazon": { "name": "Ada", "owned": [{ "key": "0a1b-2c", "title": "Tidewater" }] },
        "library": [{ "id": "amazon:0a1b-2c", "name": "Tidewater", "version": "latest" }],
    });
    std::fs::write(&file, library.to_string()).unwrap();
    let keyring = Arc::new(Keyring { kept: Mutex::new(Some(KEPT.to_string())), ..Default::default() });
    let keeper = Arc::new(Keeper::new(keyring.clone()));
    Device { dirs, root, file, keyring, keeper }
}

/// A device whose Nile answers. `None` without a Python to run the stand-in, and never on the
/// machines that try every change, where a test that does nothing would pass unnoticed.
#[cfg(unix)]
fn with_nile(name: &str) -> Option<Device> {
    if !crate::test_program::has_python() {
        return None;
    }
    let device = device(name);
    std::fs::remove_file(program(&device.dirs)).unwrap();
    crate::test_program::a_program(&program(&device.dirs), STAND_IN);
    Some(device)
}

impl Device {
    fn library(&self) -> Library {
        serde_json::from_str(&std::fs::read_to_string(&self.file).unwrap()).unwrap()
    }
    fn at(&self, now: u64) -> Option<Forgotten> {
        forget_now(&self.dirs, &self.file, &self.keeper, now)
    }
    /// The person's key is this one.
    #[cfg(unix)]
    fn has_key(&self, key: &str) {
        *self.keyring.kept.lock().unwrap() = Some(KEPT.replace("Atnr|made-up", key));
    }
    fn keyless(&self) -> bool {
        self.keyring.kept.lock().unwrap().is_none()
    }
    fn parts(&self) -> bool {
        data(&self.dirs).join(SDK).is_dir()
    }
    /// The library, with these games of Amazon's in it.
    fn has_games(&self, keys: &[&str]) -> Library {
        let games: Vec<_> = keys
            .iter()
            .map(|key| serde_json::json!({ "id": format!("amazon:{key}"), "name": key, "version": "latest" }))
            .collect();
        let library = serde_json::from_value(serde_json::json!({ "library": games })).unwrap();
        Library::save(&library, &self.file).unwrap();
        library
    }
    fn asked(&self) -> Vec<String> {
        let asked = std::fs::read_to_string(self.root.join("asked")).unwrap_or_default();
        asked.lines().map(str::to_string).collect()
    }
    #[cfg(unix)]
    fn set(&self, name: &str) {
        std::fs::write(self.root.join(name), "").unwrap();
    }
    fn lock(&self, locked: bool) {
        self.keyring.locked.store(locked, std::sync::atomic::Ordering::SeqCst);
    }
    fn untouched(&self) -> bool {
        self.library().amazon.is_some() && program(&self.dirs).is_file() && self.dirs.config.join(WINDOW).is_dir()
    }
    /// Nothing of the sign-in anywhere, and the game as it was.
    fn all_gone(&self) -> bool {
        let rooms: Vec<String> =
            self.asked().iter().filter_map(|line| Some(line.rsplit_once(" in ")?.1.to_string())).collect();
        let left: Vec<_> =
            std::fs::read_dir(home(&self.dirs)).unwrap().flatten().map(|entry| entry.file_name()).collect();
        let in_data: Vec<_> =
            std::fs::read_dir(data(&self.dirs)).unwrap().flatten().map(|entry| entry.file_name()).collect();
        let config: Vec<_> =
            std::fs::read_dir(&self.dirs.config).unwrap().flatten().map(|entry| entry.file_name()).collect();
        assert_eq!((left, in_data), (vec!["data".into()], vec![SDK.into()]));
        assert!(config.iter().all(|name| name == "library.json" || name == "library.json.lock"), "{config:?}");
        assert!(rooms.iter().all(|room| !Path::new(room).exists()));
        self.library().amazon.is_none() && self.library().library.len() == 1
    }
}

const DAY: u64 = 24 * 60 * 60;

#[cfg(unix)]
#[test]
fn a_sign_in_to_amazon_is_told_to_amazon_and_forgotten() {
    let Some(device) = with_nile("forget") else { return };
    // Another app that is at it is left to it.
    let turn = Turn::now(&device.dirs.config.join(FIRST_TRY)).unwrap();
    assert_eq!(device.at(1000), None);
    assert!(device.untouched() && device.asked().is_empty());
    drop(turn);
    let (said, came) = std::sync::mpsc::channel();
    let send = move |what| said.send(what).unwrap();
    forget_amazon(&device.dirs, &device.file, &device.library(), &device.keeper, send);
    assert_eq!(came.recv_timeout(Duration::from_secs(60)), Ok(Forgotten::TakenOff));
    assert!(device.keyless() && device.all_gone());
    assert!(device.asked().len() == 1 && device.asked()[0].starts_with("auth --logout Atnr|made-up in "));
    // From then on nothing is looked at, not even the keyring.
    assert!(!something_left(&device.dirs));
    assert_eq!(device.at(2000), None);
}

#[cfg(unix)]
#[test]
fn where_amazon_cannot_be_told_it_is_tried_for_a_week_and_no_longer() {
    let Some(device) = with_nile("away") else { return };
    device.set("away");
    for (start, now) in [1000, 1000 + DAY, 1000 + 7 * DAY - 1].into_iter().enumerate() {
        assert_eq!(device.at(now), None);
        assert!(device.untouched() && !device.keyless());
        assert_eq!(device.asked().len(), start + 1, "each start asks once");
    }
    assert_eq!(device.at(1000 + 7 * DAY), Some(Forgotten::NotTold));
    assert_eq!(device.asked().len(), 4, "a last time");
    assert!(device.keyless() && device.all_gone());
    // A first try that lies ahead (the clock was wrong) would keep the key for ever.
    let Some(device) = with_nile("clock") else { return };
    device.set("away");
    std::fs::write(device.dirs.config.join(FIRST_TRY), "9000000000").unwrap();
    assert_eq!(device.at(1000), Some(Forgotten::NotTold));
    assert!(device.all_gone());
}

/// "This device is off your account" is said only after Amazon said so.
#[cfg(unix)]
#[test]
fn only_amazons_own_yes_is_told_as_one() {
    // A key it does not take: nothing can be told with it, now or later.
    for code in ["400", "401", "403"] {
        let Some(device) = with_nile(&format!("refused-{code}")) else { return };
        device.has_key(&format!("refused {code}"));
        assert_eq!(device.at(1000), Some(Forgotten::NotTold), "{code}");
        assert!(device.all_gone() && device.keyless());
    }
    // Amazon has too much to do, or a fault of its own: another time.
    for code in ["429", "408", "500", "503"] {
        let Some(device) = with_nile(&format!("busy-{code}")) else { return };
        device.has_key(&format!("refused {code}"));
        assert_eq!(device.at(1000), None, "{code}");
        assert!(device.untouched() && !device.keyless());
    }
    // It said yes, and Nile fell over its own feet after that. Asked again, it would not know
    // the key any more, and the person would be sent to take off what is off already.
    let Some(device) = with_nile("stumbles") else { return };
    device.has_key("stumbles");
    assert_eq!(device.at(1000), Some(Forgotten::TakenOff));
    // And without its yes, a Nile that ends well has done nothing (`away`, above).
}

#[cfg(unix)]
#[test]
fn a_nile_that_says_nothing_is_given_up_on() {
    let Some(device) = with_nile("hangs") else { return };
    device.has_key("hangs");
    PATIENCE.set(Some(Duration::from_secs(3)));
    let began = std::time::Instant::now();
    assert_eq!(device.at(1000), None);
    assert!(began.elapsed() < Duration::from_secs(60), "{:?}", began.elapsed());
    assert!(device.untouched() && !device.keyless());
}

#[cfg(unix)]
#[test]
fn a_locked_keyring_that_opens_in_time_has_amazon_told() {
    let Some(device) = with_nile("locked") else { return };
    device.lock(true);
    assert_eq!(device.at(1000), None);
    assert!(device.untouched());
    device.lock(false);
    assert_eq!(device.at(2000), Some(Forgotten::TakenOff));
    assert!(device.all_gone());
}

#[test]
fn a_keyring_that_stays_locked_is_told_when_it_opens() {
    // What it owes is in the shared library for a later start.
    let device = device("shut");
    device.lock(true);
    assert_eq!((device.at(1000), device.at(1000 + 8 * DAY)), (None, Some(Forgotten::NotTold)));
    assert!(device.all_gone() && device.asked().is_empty());
    let mut sign_ins = device.library().sign_ins;
    assert_eq!(sign_ins.signed_out, ["amazon"]);
    device.lock(false);
    Keeper::new(device.keyring.clone()).fill(&mut sign_ins, Duration::from_secs(3));
    assert!(device.keyless() && sign_ins.signed_out.is_empty());
}

#[test]
fn a_sign_in_nobody_can_tell_amazon_of_is_not_kept() {
    // Nile is gone, and is not fetched for this.
    let device = device("no-nile");
    std::fs::remove_file(program(&device.dirs)).unwrap();
    assert_eq!(device.at(1000), Some(Forgotten::NotTold));
    assert!(device.all_gone() && device.keyless());
    // The library says who is signed in, and the keyring has no key: the person is told.
    let device = self::device("no-key");
    *device.keyring.kept.lock().unwrap() = None;
    assert_eq!(device.at(1000), Some(Forgotten::NotTold));
    assert!(device.all_gone() && device.asked().is_empty());
    // Nobody is signed in, and only Nile's things lie around: nobody is told of anything.
    let device = self::device("no-account");
    *device.keyring.kept.lock().unwrap() = None;
    device.has_games(&["0a1b-2c"]);
    assert_eq!(device.at(1000), None);
    assert!(device.all_gone());
}

/// The keyring's service did not run at one start, so only the private file answered, which
/// has no key: it was taken for none, and nobody was told.
#[test]
fn a_keyring_that_is_not_there_at_one_start_is_waited_for() {
    let device = device("no-keyring");
    // (Nor is there a settings folder yet, to note in when it was first tried.)
    std::fs::remove_dir_all(device.dirs.config.join(WINDOW)).unwrap();
    let elsewhere = device.root.join("library.json");
    std::fs::rename(&device.file, &elsewhere).unwrap();
    std::fs::remove_dir_all(&device.dirs.config).unwrap();
    let file = || Keeper::new(Arc::new(FileVault::new(device.root.join("secrets.json"))));
    assert_eq!(forget_now(&device.dirs, &elsewhere, &file(), 1000), None);
    std::fs::rename(&elsewhere, &device.file).unwrap();
    std::fs::create_dir_all(device.dirs.config.join(WINDOW)).unwrap();
    let without = |now| forget_now(&device.dirs, &device.file, &file(), now);
    assert_eq!((without(1000), without(1000 + DAY)), (None, None));
    assert!(device.untouched() && !device.keyless());
    // It is back the next day: this is a sign-in like any other (here without Nile).
    std::fs::remove_file(program(&device.dirs)).unwrap();
    assert_eq!(device.at(1000 + 2 * DAY), Some(Forgotten::NotTold));
    assert!(device.all_gone() && device.keyless());
    // Or it never comes back: said after a week, and what it is owed is written down.
    let device = self::device("never-a-keyring");
    let file = || Keeper::new(Arc::new(FileVault::new(device.root.join("secrets.json"))));
    let without = |now| forget_now(&device.dirs, &device.file, &file(), now);
    assert_eq!((without(1000), without(1000 + 7 * DAY)), (None, Some(Forgotten::NotTold)));
    assert!(device.all_gone());
    let mut sign_ins = device.library().sign_ins;
    Keeper::new(device.keyring.clone()).fill(&mut sign_ins, Duration::from_secs(3));
    assert!(device.keyless(), "{sign_ins:?}");
}

#[test]
fn somebody_who_never_signed_in_is_asked_nothing() {
    let device = device("no-amazon");
    let nobody = Library::default();
    // What each of them says by itself.
    assert!(signed_in_once(&device.dirs, &nobody));
    std::fs::remove_dir_all(home(&device.dirs)).unwrap();
    assert!(signed_in_once(&device.dirs, &nobody), "the window's folder");
    std::fs::remove_dir_all(device.dirs.config.join(WINDOW)).unwrap();
    assert!(signed_in_once(&device.dirs, &device.library()), "the account in the library");
    assert!(!signed_in_once(&device.dirs, &nobody));
    // Another app was through with it since the library was read.
    nobody.save(&device.file).unwrap();
    assert_eq!(device.at(1000), None);
    assert!(!device.keyless(), "the keyring was not asked");
    assert!(!home(&device.dirs).exists());
}

#[test]
fn a_library_that_cannot_be_read_is_left_as_it_is_and_so_are_the_parts_games_look_for() {
    let device = device("broken");
    std::fs::write(&device.file, "{ cut sho").unwrap();
    std::fs::remove_file(program(&device.dirs)).unwrap();
    assert_eq!(device.at(1000), Some(Forgotten::NotTold));
    assert_eq!(std::fs::read_to_string(&device.file).unwrap(), "{ cut sho");
    assert!(device.keyless() && device.parts() && !something_left(&device.dirs));
}

/// The damaged one was set aside, and a new one begun: it knows of no game, and they are here.
#[test]
fn a_new_library_does_not_take_the_parts_from_the_games_that_are_here() {
    let layouts = [("Amazon/0a1b-2c/bin/tide.exe", "MZ"), ("Windows/0a1b-2c-windows-0a/run", SDK_PATH)];
    for (n, (file, text)) in layouts.into_iter().enumerate() {
        let device = device(&format!("begun-anew-{n}"));
        let file = device.dirs.applications.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        device.has_games(&[]);
        std::fs::remove_file(program(&device.dirs)).unwrap();
        assert_eq!(device.at(1000), Some(Forgotten::NotTold));
        assert!(device.parts() && file.is_file(), "{file:?}");
    }
    // No game in it, and none on the disk: another program for Windows looks for nothing.
    let device = device("no-games");
    let other = device.dirs.applications.join("Windows/kestrel-0b");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("run"), "#!/bin/sh\n").unwrap();
    device.has_games(&[]);
    std::fs::remove_file(program(&device.dirs)).unwrap();
    assert_eq!(device.at(1000), Some(Forgotten::NotTold));
    assert!(!home(&device.dirs).exists() && other.is_dir());
}

/// As version 0.12 wrote it to a game's launcher.
const SDK_PATH: &str = "#!/bin/sh\nexport AMAZON_GAMES_SDK_PATH='/a/Amazon/.nile/data/SDK'\n";

/// The way a game is kept on Windows, and what goes with the last one.
#[test]
fn a_game_is_removed_whole_and_no_other_and_the_parts_go_with_the_last() {
    let device = device("remove");
    let games = device.dirs.applications.join("Amazon");
    let program_of = |key: &str| games.join(key).join("bin").join("tide.exe");
    for key in ["0a1b", "0c2d"] {
        std::fs::create_dir_all(games.join(key).join("bin")).unwrap();
        std::fs::write(program_of(key), "MZ").unwrap();
        std::fs::write(games.join(key).join("data.pak"), "a").unwrap();
    }
    let mut library = device.has_games(&["0a1b", "0c2d"]);
    for (key, others) in [("0a1b", true), ("0c2d", false)] {
        let mut entry = library.remove(&format!("amazon:{key}")).unwrap();
        (entry.store_managed, entry.path) = (true, Some(program_of(key).display().to_string()));
        assert!(crate::install::remove_app(&device.dirs, &library, &entry));
        assert!(!games.join(key).exists());
        assert_eq!((games.join("0c2d/data.pak").exists(), device.parts()), (others, others), "after {key}");
    }
    // The sign-in was still to be ended: Nile waits for that, and then nothing is left.
    assert!(program(&device.dirs).is_file());
    clear_niles_own(&device.dirs, false);
    assert!(!games.exists());
}

#[test]
fn what_an_app_that_was_ended_left_is_cleared_away_and_a_run_that_is_going_is_not() {
    let Device { dirs, .. } = device("left");
    // As an app that was ended leaves it: the folder, and a lock that nobody holds.
    let left = home(&dirs).join(format!("{ON_DISK}1-1"));
    std::fs::create_dir_all(left.join("nile")).unwrap();
    std::fs::write(left.join("nile/current_user.json"), "{}").unwrap();
    std::fs::write(lock_of(&left), "").unwrap();
    let going = Room::open(&dirs, &for_nile(KEPT).unwrap()).unwrap();
    assert!(!left.exists() && !lock_of(&left).exists());
    clear_away(&dirs);
    clear_niles_own(&dirs, true);
    assert!(going.at("user.json").is_file() && going.unpacked.is_dir());
    let (folder, unpacked) = (going.folder.clone(), going.unpacked.clone());
    drop(going);
    assert!([&folder, &unpacked].iter().all(|gone| !gone.exists() && !lock_of(gone).exists()));
}

#[cfg(unix)]
#[test]
fn the_key_is_for_the_person_alone_while_amazon_is_asked() {
    use std::os::unix::fs::PermissionsExt;
    let Device { dirs, .. } = device("room");
    let room = Room::open(&dirs, &for_nile(KEPT).unwrap()).unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&room.folder), mode(&room.unpacked)), (0o700, 0o700));
    assert_eq!(mode(&room.at("user.json")), 0o600);
}

/// Only where nobody else can look into that place; or it is on the disk, for the person alone.
#[cfg(target_os = "linux")]
#[test]
fn the_key_is_in_memory_where_that_is_the_persons_own() {
    use std::os::unix::fs::PermissionsExt;
    let Device { dirs, root, .. } = device("memory");
    let memory = root.join("memory");
    std::fs::create_dir(&memory).unwrap();
    MEMORY.set(Some(memory.clone().into_os_string()));
    for (mode, there) in [(0o700, true), (0o750, false), (0o701, false), (0o755, false)] {
        std::fs::set_permissions(&memory, std::fs::Permissions::from_mode(mode)).unwrap();
        let room = Room::open(&dirs, &for_nile(KEPT).unwrap()).unwrap();
        assert_eq!(room.folder.starts_with(&memory), there, "{mode:o}");
        assert_eq!(room.folder.starts_with(home(&dirs)), !there, "{mode:o}");
    }
    MEMORY.set(Some("not/a/whole/path".into()));
    assert_eq!(in_memory(), None);
}
