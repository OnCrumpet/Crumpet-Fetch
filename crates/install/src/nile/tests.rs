//! Against a stand-in for Nile: a short Python program that says the same lines as version
//! 1.2.0's source does.

use super::*;
use crate::test_program::a_program;
use crumpet_fetch::error::Error;
use crumpet_fetch_accounts::secrets::{Place, Vault};
use std::sync::Mutex;

const KEPT: &str = r#"{"key":"Atnr|made-up","name":"Ada","serial":"0A1B","user":"amzn1.account.MADEUP"}"#;

const STAND_IN: &str = r#"#!/usr/bin/env python3
import json, os, sys
own = os.path.join(os.environ["NILE_CONFIG_PATH"], "nile")
root = os.path.join(os.getcwd(), "..", "..", "..")
def told(name): return os.path.exists(os.path.join(root, name))
def log(text): print(text, file=sys.stderr, flush=True)
who = json.load(open(os.path.join(own, "user.json")))["tokens"]["bearer"]["refresh_token"]
with open(os.path.join(root, "asked"), "a") as asked:
    asked.write(" ".join(sys.argv[1:]) + " " + who + " in " + own + "\n")
if who == "old":
    log("ERROR [AUTH_MANAGER]:\t Failed to refresh the token <Response [400]>")
    sys.exit(1)
if told("away"):
    log("ERROR [AUTH_MANAGER]:\t Failed to deregister a device")
else:
    log("INFO [AUTH_MANAGER]:\t Successfully deregistered a device")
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

/// `None` without a Python to run the stand-in.
fn device(name: &str) -> Option<Device> {
    let dirs = crate::legendary::tests::device(&format!("nile-{name}"))?;
    let root = dirs.applications.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(data(&dirs).join("SDK/Amazon Games Services")).unwrap();
    std::fs::create_dir_all(data(&dirs).join("manifests")).unwrap();
    for list in ["library.json", "installed.json", "manifests/amzn1.adg.product.0a1b-2c.raw"] {
        std::fs::write(data(&dirs).join(list), "[]").unwrap();
    }
    a_program(&program(&dirs), STAND_IN);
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
    Some(Device { dirs, root, file, keyring, keeper })
}

impl Device {
    fn library(&self) -> Library {
        serde_json::from_str(&std::fs::read_to_string(&self.file).unwrap()).unwrap()
    }
    fn at(&self, now: u64) -> Option<Forgotten> {
        forget_now(&self.dirs, &self.file, &self.keeper, now)
    }
    fn asked(&self) -> Vec<String> {
        let asked = std::fs::read_to_string(self.root.join("asked")).unwrap_or_default();
        asked.lines().map(str::to_string).collect()
    }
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

#[test]
fn a_sign_in_to_amazon_is_told_to_amazon_and_forgotten() {
    let Some(device) = device("forget") else { return };
    // Another app that is at it is left to it.
    let turn = Turn::now(&device.dirs.config.join(FIRST_TRY)).unwrap();
    assert_eq!(device.at(1000), None);
    assert!(device.untouched() && device.asked().is_empty());
    drop(turn);
    let (said, came) = std::sync::mpsc::channel();
    let send = move |what| said.send(what).unwrap();
    forget_amazon(&device.dirs, &device.file, &device.library(), &device.keeper, send);
    assert_eq!(came.recv_timeout(Duration::from_secs(20)), Ok(Forgotten::TakenOff));
    assert_eq!(*device.keyring.kept.lock().unwrap(), None);
    assert!(device.all_gone());
    assert!(device.asked().len() == 1 && device.asked()[0].starts_with("auth --logout Atnr|made-up in "));
    // From then on nothing is looked at, not even the keyring.
    assert!(!something_left(&device.dirs));
    assert_eq!(device.at(2000), None);
    // The last game removed, nothing of Amazon's own is kept either.
    clear_niles_own(&device.dirs, false);
    assert!(!device.dirs.applications.join("Amazon").exists());
}

#[test]
fn where_amazon_cannot_be_told_it_is_tried_for_a_week_and_no_longer() {
    let Some(device) = device("away") else { return };
    device.set("away");
    for (start, now) in [1000, 1000 + DAY, 1000 + 7 * DAY - 1].into_iter().enumerate() {
        assert_eq!(device.at(now), None);
        assert!(device.untouched() && device.keyring.kept.lock().unwrap().is_some());
        assert_eq!(device.asked().len(), start + 1, "each start asks once");
    }
    assert_eq!(device.at(1000 + 7 * DAY), Some(Forgotten::NotTold));
    assert_eq!(device.asked().len(), 4, "a last time");
    assert!(device.keyring.kept.lock().unwrap().is_none() && device.all_gone());
}

#[test]
fn a_locked_keyring_is_waited_for_and_told_when_it_opens() {
    let Some(device) = device("locked") else { return };
    device.lock(true);
    assert_eq!(device.at(1000), None);
    assert!(device.untouched());
    // It opens in time: Amazon is asked as ever.
    device.lock(false);
    assert_eq!(device.at(2000), Some(Forgotten::TakenOff));
    assert!(device.all_gone());

    // Or it does not, for a week: what it owes is in the shared library for a later start.
    let Some(device) = self::device("shut") else { return };
    device.lock(true);
    assert_eq!((device.at(1000), device.at(1000 + 8 * DAY)), (None, Some(Forgotten::NotTold)));
    assert!(device.all_gone() && device.asked().is_empty());
    let mut sign_ins = device.library().sign_ins;
    assert_eq!(sign_ins.signed_out, ["amazon"]);
    device.lock(false);
    Keeper::new(device.keyring.clone()).fill(&mut sign_ins, Duration::from_secs(3));
    assert!(device.keyring.kept.lock().unwrap().is_none() && sign_ins.signed_out.is_empty());
}

#[test]
fn a_sign_in_nobody_can_tell_amazon_of_is_not_kept() {
    // Amazon knows the key no more: the device is off the list, or will be.
    let Some(device) = device("dead") else { return };
    *device.keyring.kept.lock().unwrap() = Some(KEPT.replace("Atnr|made-up", "old"));
    assert_eq!(device.at(1000), Some(Forgotten::TakenOff));
    assert!(device.all_gone() && device.keyring.kept.lock().unwrap().is_none());
    // Nile is gone, and is not fetched for this.
    let Some(device) = self::device("no-nile") else { return };
    std::fs::remove_file(program(&device.dirs)).unwrap();
    assert_eq!(device.at(1000), Some(Forgotten::NotTold));
    assert!(device.all_gone() && device.keyring.kept.lock().unwrap().is_none());
    // No key, only what lay around it: nobody is told of anything.
    let Some(device) = self::device("no-key") else { return };
    *device.keyring.kept.lock().unwrap() = None;
    assert_eq!(device.at(1000), None);
    assert!(device.all_gone() && device.asked().is_empty());
    // A first try that lies ahead (the clock was wrong) would keep the key for ever.
    let Some(device) = self::device("clock") else { return };
    device.set("away");
    std::fs::write(device.dirs.config.join(FIRST_TRY), "9000000000").unwrap();
    assert_eq!(device.at(1000), Some(Forgotten::NotTold));
    assert!(device.all_gone());
}

#[test]
fn somebody_who_never_signed_in_is_asked_nothing() {
    let Some(device) = device("no-amazon") else { return };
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
    assert!(device.keyring.kept.lock().unwrap().is_some(), "the keyring was not asked");
    assert!(!home(&device.dirs).exists());
}

#[test]
fn what_an_app_that_was_ended_left_is_cleared_away_and_a_run_that_is_going_is_not() {
    let Some(Device { dirs, .. }) = device("left") else { return };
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
