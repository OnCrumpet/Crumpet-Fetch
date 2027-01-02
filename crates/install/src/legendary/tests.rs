//! Against a stand-in for Legendary: a short Python program that reads and writes the same
//! files and says the same lines as version 0.21.1's source does.

use super::*;
use crate::test_program::a_program;
use crumpet_fetch_accounts::secrets::{FileVault, Keeper, EPIC};
use std::sync::Arc;

const CODE: &str = "0123456789abcdef0123456789abcdef";

const STAND_IN: &str = r#"#!/usr/bin/env python3
import json, os, sys, time
home = os.environ["LEGENDARY_CONFIG_PATH"]
user = os.path.join(home, "user.json")
words = [w for w in sys.argv[1:] if w != "-y"]
with open(os.path.join(home, "..", "asked"), "a") as asked:
    asked.write(" ".join(words) + "\n")
def log(text):
    print(text, file=sys.stderr, flush=True)
def set_to(name):
    return os.path.exists(os.path.join(home, "..", name))
if words[0] == "install" and set_to("busy"):
    log("[cli] CRITICAL: Failed to acquire installed data lock, only one instance of Legendary may install/import/move applications at a time.")
    sys.exit(0)
def session(n):
    with open(user, "w") as f:
        json.dump({"access_token": "a%d" % n, "refresh_token": "r%d" % n, "account_id": "7", "displayName": "Ada",
                   "expires_at": "2026-12-24T20:00:00.000Z", "acr": "x"}, f)
if words[0] == "auth":
    if words[2].startswith("0"):
        session(1)
    else:
        log("[cli] ERROR: Login attempt failed, please see log for details.")
    sys.exit(0)
if not os.path.exists(user):
    log("[cli] ERROR: Login failed!")
    sys.exit(1)
now = json.load(open(user))
if now["refresh_token"] == "old":
    os.remove(user)
    log("[cli] ERROR: Login failed! See https://epic.example/?token=secret for more")
    sys.exit(1)
session(int(now["refresh_token"][1:]) + 1)
if words[0] == "list":
    open(os.path.join(home, "..", "renewed"), "w").write("")
    if set_to("list-waits"):
        time.sleep(60)
    if set_to("list-fails"):
        log("[cli] ERROR: Epic is resting.")
        sys.exit(1)
    # A library too large for one go: each notes some more of it, and Epic refuses the next.
    # (The real one ends with a Python error there, which is no line of its log.)
    if set_to("large"):
        notes = os.path.join(home, "metadata")
        os.makedirs(notes, exist_ok=True)
        steps = open(os.path.join(home, "..", "large")).read().split()
        if steps:
            open(os.path.join(home, "..", "large"), "w").write(" ".join(steps[1:]))
            if steps[0] == "again":
                # (Told more about a thing already noted; a later time, whatever the clock.)
                then = os.stat(os.path.join(notes, "0.json")).st_mtime + 5
                os.utime(os.path.join(notes, "0.json"), (then, then))
                sys.exit(1)
            for _ in range(int(steps[0])):
                open(os.path.join(notes, "%d.json" % len(os.listdir(notes))), "w").write("{}")
            sys.exit(1)
    print(json.dumps([{"app_name": "Tide", "app_title": "Tidewater", "asset_infos": {"Windows": {"build_version": "1.2"}},
                       "metadata": {"namespace": "0a1b"}, "dlcs": []}]))
elif words[0] == "launch":
    print(json.dumps({"egl_parameters": ["-AUTH_LOGIN=unused", "-AUTH_PASSWORD=once", "-epicusername=Ada B"]}))
elif words[0] == "install" and words[1] == "TideMore":
    log("[cli] INFO: Download size: 1.00 MiB (Compression savings: 1.0%)")
    log("[DLManager] INFO: All done! Download manager quitting...")
    log("[cli] INFO: Finished installation process in 1.00 seconds.")
    all = json.load(open(os.path.join(home, "installed.json")))
    all["TideMore"] = {"install_path": all["Tide"]["install_path"], "executable": ""}
    json.dump(all, open(os.path.join(home, "installed.json"), "w"))
elif words[0] == "install" and words[1] == "TideGone":
    log("[cli] ERROR: Could not find that in your library.")
    sys.exit(1)
elif words[0] == "install":
    base, name = words[words.index("--base-path") + 1], words[words.index("--game-folder") + 1]
    folder = os.path.join(base, name)
    notes = os.path.join(home, "installed.json")
    known = json.load(open(notes)).get("Tide") if os.path.exists(notes) else None
    if known and known.get("needs_verification"):
        log('[cli] INFO: Verifying "Tidewater" version "1.2"')
        time.sleep(0.8)
        open(os.path.join(home, "..", "looked"), "w").write(str(os.path.lexists(user)))
    if known and not known.get("needs_verification") and not set_to("newer"):
        log("[cli] INFO: Download size is 0, the game is either already up to date or has not changed. Exiting...")
        sys.exit(0)
    os.makedirs(os.path.join(folder, "bin"), exist_ok=True)
    log("[cli] INFO: Download size: 10.00 MiB (Compression savings: 1.0%)")
    if set_to("full"):
        print("\nInstallation requirements check returned the following results:")
        print(" ! Failure: Not enough available disk space! 3 GiB < 60 GiB")
        log("[cli] CRITICAL: Installation cannot proceed, exiting.")
        sys.exit(1)
    log("[DLManager] INFO: = Progress: 50.00% (5/10), Running for 00:00:01, ETA: 00:00:01")
    if os.path.exists(os.path.join(home, "..", "slow")):
        time.sleep(0.8)
        open(os.path.join(home, "..", "left"), "w").write(str(os.path.lexists(user)))
        time.sleep(60)
    open(os.path.join(folder, "bin", "tide.exe"), "w").write("MZ")
    if set_to("cannot-write"):
        # (One it cannot write is in its list of finished ones all the same. The game is
        # noted only once the downloading has ended.)
        os.makedirs(os.path.join(home, "tmp"), exist_ok=True)
        with open(os.path.join(home, "tmp", "Tide.resume"), "w") as finished:
            finished.write("h1:bin/good: one.pak\nh2:bin/tide.exe\nh3:bin/later.pak\n")
        if set_to("no-room"):
            log("[FileWorker] WARNING: Something in writing a file failed: OSError(28, 'No space left on device')")
        log("[DLManager] CRITICAL: Writing for bin/tide.exe.tmp failed!")
        time.sleep(60)
    json.dump({"Tide": {"install_path": folder, "executable": "Bin\\\\Tide.exe", "launch_parameters": "-windowed \"-name=a b\"",
                        "version": "1.2"}}, open(notes, "w"))
    if not set_to("dies"):
        log("[DLManager] INFO: All done! Download manager quitting...")
    log("[cli] INFO: Finished installation process in 1.00 seconds.")
"#;

const LENT: &str = r#"{"refresh_token":"r1","account_id":"7","displayName":"Ada"}"#;

/// A keyring.
#[derive(Default)]
pub(crate) struct Ring(Mutex<Option<String>>);
impl Kept for Ring {
    fn session(&self) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn sign_outs(&self) -> u32 {
        0
    }
    fn keep(&self, session: &str, _: u32) -> Result<()> {
        *self.0.lock().unwrap() = Some(session.to_string());
        Ok(())
    }
}

pub(crate) struct NoNet;
impl Http for NoNet {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        panic!("Legendary is here already: {url} is not fetched")
    }
}

/// A device with the stand-in where Legendary goes; `None` without a Python to run it.
pub(crate) fn device(name: &str) -> Option<Dirs> {
    if !crate::test_program::has_python() {
        return None;
    }
    let root = std::env::temp_dir().join(format!("crumpet-legendary-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let programs = std::env::split_paths(&std::env::var_os("PATH")?).collect::<Vec<_>>();
    let dirs = Dirs {
        downloads: root.join("downloads"),
        applications: root.join("apps with a space"),
        menu: root.join("menu"),
        flatpak: root.join("flatpak"),
        elevate: root.join("pkexec"),
        terminal: None,
        flatpak_roots: vec![],
        programs,
        cache: root.join("cache"),
        config: root.join("config"),
        desktop: None,
    };
    std::fs::create_dir_all(home(&dirs)).unwrap();
    a_program(&program(&dirs), STAND_IN);
    Some(dirs)
}

fn nothing_left(dirs: &Dirs) -> bool {
    std::fs::symlink_metadata(data(dirs).join("user.json")).is_err()
}

#[test]
fn signing_in_answers_the_session_and_leaves_it_nowhere() {
    let Some(dirs) = device("sign-in") else { return };
    let (kept, account) = sign_in(&NoNet, &dirs, CODE, &mut || true).unwrap();
    assert_eq!((account.name.as_str(), account.owned.len()), ("Ada", 1));
    assert!(account.owns_key("0a1b"));
    assert!(kept.contains("\"r2\""), "the list was asked with r1, and Epic gave r2: {kept}");
    assert!(nothing_left(&dirs));
    // A code Epic does not know.
    let wrong = CODE.replace('0', "f");
    let said = sign_in(&NoNet, &dirs, &wrong, &mut || true).unwrap_err().to_string();
    assert!(said.contains("did not know that sign-in"), "{said}");
    assert!(nothing_left(&dirs));
    // Something that is no code never reaches the command line.
    assert!(sign_in(&NoNet, &dirs, "--config-file=/etc/passwd", &mut || true).is_err());
}

#[test]
fn a_session_epic_refuses_is_told_apart_and_no_address_is_repeated() {
    let Some(dirs) = device("refused") else { return };
    assert!(library(&NoNet, &dirs, &Ring::default(), &mut || true)
        .unwrap_err()
        .to_string()
        .contains("Sign in to Epic"));
    let ring = Ring::default();
    ring.keep(r#"{"refresh_token":"old","account_id":"7","displayName":"Ada"}"#, 0).unwrap();
    let said = library(&NoNet, &dirs, &ring, &mut || true).unwrap_err().to_string();
    assert!(said.contains("Sign in to Epic again"), "{said}");
    assert!(nothing_left(&dirs));
    let line = "[cli] ERROR: Login failed! See https://epic.example/?token=secret for more";
    assert_eq!(error_in(line).as_deref(), Some("Login failed! See for more"));
}

#[test]
fn a_game_is_downloaded_found_and_forgotten_once_its_folder_is_gone() {
    let Some(dirs) = device("download") else { return };
    let ring = Ring::default();
    ring.keep(r#"{"refresh_token":"r1","account_id":"7","displayName":"Ada"}"#, 0).unwrap();
    let folder = dirs.applications.join("Epic").join("Tide");
    // What Legendary noted of what is owned: one add-on that comes, one that is gone from
    // the account, one that is no download, and another game's.
    let notes = data(&dirs).join("metadata");
    std::fs::create_dir_all(&notes).unwrap();
    let note = |name: &str, text: &str| std::fs::write(notes.join(format!("{name}.json")), text).unwrap();
    note("Tide", r#"{"app_name":"Tide","metadata":{"id":"i1"}}"#);
    note("TideMore", r#"{"app_name":"TideMore","asset_infos":{"Windows":{}},"metadata":{"mainGameItem":{"id":"i1"}}}"#);
    note("TideGone", r#"{"app_name":"TideGone","asset_infos":{"Windows":{}},"metadata":{"mainGameItem":{"id":"i1"}}}"#);
    note("InIt", r#"{"app_name":"InIt","asset_infos":{},"metadata":{"mainGameItem":{"id":"i1"}}}"#);
    note("Other", r#"{"app_name":"Other","asset_infos":{"Windows":{}},"metadata":{"mainGameItem":{"id":"i2"}}}"#);
    assert_eq!(add_ons(&dirs, "Tide"), ["TideGone", "TideMore"]);
    let mut told = Vec::new();
    let mut progress = |done: u64, whole: Option<u64>| {
        told.push((done, whole));
        true
    };
    let game = download(&NoNet, &dirs, &ring, "Tide", "windows", &folder, &mut progress).unwrap();
    assert_eq!(game.program, folder.join("bin").join("tide.exe"));
    assert_eq!(game.words, ["-windowed", "-name=a b"]);
    assert!(told.contains(&(5 * 1024 * 1024, Some(10 * 1024 * 1024))), "{told:?}");
    assert!(ring.session().unwrap().unwrap().contains("\"r4\"") && nothing_left(&dirs));
    assert!(std::fs::read_to_string(data(&dirs).join("installed.json")).unwrap().contains("TideMore"));
    assert_eq!(words_to_start(&dirs, &ring, "Tide").unwrap()[2], "-epicusername=Ada B");
    assert!(nothing_left(&dirs));
    // Its folder gone, Legendary is not told to bring up to date what is not there.
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(here(&dirs, "Tide"), None);
    forget_missing(&dirs, "Tide").unwrap();
    assert_eq!(std::fs::read_to_string(data(&dirs).join("installed.json")).unwrap(), "{}");
    assert!(download(&NoNet, &dirs, &ring, "../x", "windows", &folder, &mut |_, _| true).is_err());
}

#[test]
fn stopping_a_download_stops_legendary_and_the_session_was_gone_long_before() {
    let Some(dirs) = device("stopped") else { return };
    std::fs::write(home(&dirs).join("slow"), "").unwrap();
    let ring = Ring::default();
    ring.keep(r#"{"refresh_token":"r1","account_id":"7","displayName":"Ada"}"#, 0).unwrap();
    let (left, from) = (home(&dirs).join("left"), std::time::Instant::now());
    let folder = dirs.applications.join("Epic").join("Tide");
    let stopped = download(&NoNet, &dirs, &ring, "Tide", "windows", &folder, &mut |_, _| !left.is_file());
    assert!(matches!(stopped, Err(Error::Cancelled)), "{stopped:?}");
    assert!(from.elapsed() < Duration::from_secs(20));
    assert_eq!(std::fs::read_to_string(&left).unwrap(), "False", "no session lay there while it downloaded");
    assert!(ring.session().unwrap().unwrap().contains("\"r2\""));
}

#[test]
fn a_download_that_failed_is_not_told_as_done_though_legendary_ends_well() {
    let Some(dirs) = device("ends-well") else { return };
    let ring = Ring::default();
    ring.keep(LENT, 0).unwrap();
    let folder = dirs.applications.join("Epic").join("Tide");
    let set = |name: &str, on: bool| match on {
        true => std::fs::write(home(&dirs).join(name), "").unwrap(),
        false => std::fs::remove_file(home(&dirs).join(name)).unwrap(),
    };
    let get = || download(&NoNet, &dirs, &ring, "Tide", "windows", &folder, &mut |_, _| true);
    let told = |got: Result<Here>| got.unwrap_err().told("Tidewater");
    let noted = || std::fs::read_to_string(data(&dirs).join("installed.json")).unwrap_or_default();
    set("busy", true);
    assert_eq!(told(get()).summary, "Another game from Epic is being downloaded.");
    set("busy", false);
    set("full", true);
    let full = told(get());
    assert_eq!(full.summary, "Tidewater could not be installed.");
    assert_eq!(full.action, crumpet_fetch::told::Action::FreeRoom);
    set("full", false);
    // Noted as whole by Legendary, which would have nothing to fetch the next time.
    set("dies", true);
    let failed = told(get());
    assert!(failed.detail.contains("without saying why"), "{failed:?}");
    assert!(noted().contains(r#""needs_verification":true"#), "{}", noted());
    set("dies", false);
    assert_eq!(get().unwrap().version, "1.2");
    let there = std::fs::read_to_string(home(&dirs).join("looked")).unwrap();
    assert_eq!(there, "False", "no session lay there while the files were looked through");
    assert!(!noted().contains("needs_verification"));
    // Up to date already: nothing to fetch is no failure.
    get().unwrap();
    get().unwrap();
    assert!(nothing_left(&dirs));
}

#[test]
fn a_download_with_a_file_that_cannot_be_written_goes_on_from_the_files_before_it() {
    let Some(dirs) = device("cannot-write") else { return };
    let ring = Ring::default();
    ring.keep(LENT, 0).unwrap();
    let folder = dirs.applications.join("Epic").join("Tide");
    let set = |name: &str| std::fs::write(home(&dirs).join(name), "").unwrap();
    let get = || download(&NoNet, &dirs, &ring, "Tide", "windows", &folder, &mut |_, _| true);
    let (finished, notes) = (data(&dirs).join("tmp/Tide.resume"), data(&dirs).join("installed.json"));
    let from = std::time::Instant::now();
    set("cannot-write");
    let failed = get().unwrap_err().told("Tidewater");
    assert!(failed.detail.contains("Legendary said: Writing for bin/tide.exe.tmp failed!"), "{failed:?}");
    assert!(from.elapsed() < Duration::from_secs(20), "it is stopped at once");
    assert!(!notes.exists(), "a first download is not noted yet, so nothing can be looked through");
    assert_eq!(std::fs::read_to_string(&finished).unwrap(), "h1:bin/good: one.pak\n");
    set("no-room");
    assert_eq!(
        get().unwrap_err().told("Tidewater").action,
        crumpet_fetch::told::Action::FreeRoom,
        "the disk filled on the way"
    );
    assert_eq!(std::fs::read_to_string(&finished).unwrap(), "h1:bin/good: one.pak\n");
    // One that is here and being brought up to date is looked through instead.
    std::fs::remove_file(home(&dirs).join("cannot-write")).unwrap();
    get().unwrap();
    set("newer");
    set("cannot-write");
    // (Where even that cannot be noted, the list it goes on from stays, and the person is
    // told of the full disk all the same.)
    std::fs::create_dir(data(&dirs).join("installed.part")).unwrap();
    assert_eq!(get().unwrap_err().told("Tidewater").action, crumpet_fetch::told::Action::FreeRoom);
    assert_eq!(std::fs::read_to_string(&finished).unwrap(), "h1:bin/good: one.pak\n");
    std::fs::remove_dir(data(&dirs).join("installed.part")).unwrap();
    get().unwrap_err();
    assert!(std::fs::read_to_string(&notes).unwrap().contains(r#""needs_verification":true"#));
    assert!(!finished.exists(), "a list that is believed without a look");
}

#[test]
fn a_new_key_is_kept_also_when_nobody_waits_for_the_list() {
    let Some(dirs) = device("list-left") else { return };
    std::fs::write(home(&dirs).join("list-waits"), "").unwrap();
    let ring = Ring::default();
    ring.keep(LENT, 0).unwrap();
    let renewed = home(&dirs).join("renewed");
    let stopped = library(&NoNet, &dirs, &ring, &mut || !renewed.is_file());
    assert!(matches!(stopped, Err(Error::Cancelled)), "{stopped:?}");
    assert!(ring.session().unwrap().unwrap().contains("\"r2\"") && nothing_left(&dirs));
    // Signed out meanwhile: the new key signs nobody in again.
    std::fs::remove_file(&renewed).unwrap();
    let stopped = library(&NoNet, &dirs, &ring, &mut || {
        let on = !renewed.is_file();
        if !on {
            *ring.0.lock().unwrap() = None;
        }
        on
    });
    assert!(stopped.is_err());
    assert_eq!(ring.session().unwrap(), None);
}

/// The person signs out right after the session was looked at for the second time: once
/// lent, once to see whether they are still signed in.
struct SignsOut(Keeper, Mutex<u32>);
impl Kept for SignsOut {
    fn session(&self) -> Result<Option<String>> {
        let session = self.0.session();
        let mut looks = self.1.lock().unwrap();
        *looks += 1;
        if *looks == 2 {
            self.0.forget(EPIC);
        }
        session
    }
    fn sign_outs(&self) -> u32 {
        Kept::sign_outs(&self.0)
    }
    fn keep(&self, session: &str, sign_outs: u32) -> Result<()> {
        self.0.keep(session, sign_outs)
    }
}

#[test]
fn signed_out_just_before_the_new_key_is_kept_nobody_is_signed_in_again() {
    let Some(dirs) = device("signs-out") else { return };
    let file = dirs.config.join("secrets.json");
    let keeper = Keeper::new(Arc::new(FileVault::new(file.clone())));
    keeper.put(EPIC, LENT).unwrap();
    let kept = SignsOut(keeper, Mutex::default());
    let said = library(&NoNet, &dirs, &kept, &mut || true).unwrap_err().to_string();
    assert!(said.contains("Sign in to Epic"), "{said}");
    assert_eq!((*kept.1.lock().unwrap(), kept.0.look(EPIC)), (2, Some(None)));
    assert!(!std::fs::read_to_string(&file).unwrap_or_default().contains("refresh_token"));
    assert!(nothing_left(&dirs));
}

#[test]
fn a_sign_in_whose_list_does_not_come_is_none() {
    let Some(dirs) = device("no-list") else { return };
    std::fs::write(home(&dirs).join("list-fails"), "").unwrap();
    assert!(sign_in(&NoNet, &dirs, CODE, &mut || true).is_err());
    assert!(nothing_left(&dirs));
    let asked = std::fs::read_to_string(home(&dirs).join("asked")).unwrap();
    assert_eq!(asked.matches("list ").count(), 2, "asked once more before giving up");
}

/// How often the list was asked for, and what came of it, where each try before the last one
/// noted so many more things.
fn large(name: &str, steps: &str) -> Option<(usize, Result<EpicAccount>)> {
    let dirs = device(name)?;
    std::fs::write(home(&dirs).join("large"), steps).unwrap();
    let ring = Ring::default();
    ring.keep(LENT, 0).unwrap();
    let answer = library(&NoNet, &dirs, &ring, &mut || true);
    assert!(nothing_left(&dirs));
    let asked = lists(&dirs);
    assert!(ring.session().unwrap().unwrap().contains(&format!("\"r{}\"", asked + 1)), "each new key is kept");
    Some((asked, answer))
}

fn lists(dirs: &Dirs) -> usize {
    std::fs::read_to_string(home(dirs).join("asked")).unwrap().matches("list ").count()
}

#[test]
fn a_library_epic_does_not_tell_in_one_go_is_asked_on_for_as_long_as_that_brings_more() {
    let Some((asked, answer)) = large("large", "500 280 0 0 again 0 0 9") else { return };
    assert_eq!((asked, answer.unwrap().owned.len()), (9, 1));
}

#[test]
fn how_much_of_a_library_has_come_is_known_while_the_rest_is_waited_for() {
    let Some(dirs) = device("read-so-far") else { return };
    std::fs::write(home(&dirs).join("large"), "2 3").unwrap();
    assert_eq!(read_so_far(&dirs), 0);
    let mut seen = vec![0];
    let pause = Duration::from_millis(700);
    let ring = Ring::default();
    ring.keep(LENT, 0).unwrap();
    let all = library_with(&NoNet, &dirs, &ring, &[pause], false, &mut || {
        let now = read_so_far(&dirs);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        true
    });
    all.unwrap();
    // (Each thing is a file of its own, so a question may also come between two of them.)
    assert!(seen.contains(&2) && seen.ends_with(&[5]), "{seen:?}");
    signed_out(&dirs);
    assert_eq!(read_so_far(&dirs), 0, "the next person's is counted from the start");
}

#[test]
fn a_library_that_brings_nothing_more_is_given_up() {
    let Some((asked, answer)) = large("large-ends", "500 0 0 0 9") else { return };
    assert!(answer.is_err());
    assert_eq!(asked, 1 + PAUSES.len());
}

#[test]
fn a_list_that_never_brought_anything_is_not_asked_for_again() {
    let Some((asked, answer)) = large("large-never", "0 9") else { return };
    assert!(answer.is_err());
    assert_eq!(asked, 1);
}

#[test]
fn a_library_without_an_end_is_not_asked_for_for_ever_also_when_signing_in() {
    let Some((asked, answer)) = large("large-endless", &"1 ".repeat(50)) else { return };
    assert!(answer.is_err());
    assert_eq!(asked, TRIES);
    let dirs = device("large-sign-in").unwrap();
    std::fs::write(home(&dirs).join("large"), "1 ".repeat(50)).unwrap();
    assert!(sign_in(&NoNet, &dirs, CODE, &mut || true).is_err());
    assert_eq!(lists(&dirs), TRIES);
}

#[test]
fn nobody_waits_out_a_pause_who_has_stopped_the_sign_in() {
    let Some(dirs) = device("large-stop") else { return };
    std::fs::write(home(&dirs).join("large"), "5 5 5").unwrap();
    let ring = Ring::default();
    ring.keep(LENT, 0).unwrap();
    let noted = data(&dirs).join("metadata").join("4.json");
    // (Stopped once the first try has ended, which hands the session back.)
    let pause = Duration::from_secs(20);
    let begun = std::time::Instant::now();
    let stopped = library_with(&NoNet, &dirs, &ring, &[pause], false, &mut || !(noted.exists() && nothing_left(&dirs)));
    assert!(matches!(stopped, Err(Error::Cancelled)), "{stopped:?}");
    assert!(begun.elapsed() < pause && lists(&dirs) == 1);
}

#[test]
fn a_session_left_by_an_app_that_ended_too_early_is_not_lost_and_signing_out_removes_it() {
    let Some(dirs) = device("left-over") else { return };
    let ring = Ring::default();
    ring.keep(LENT, 0).unwrap();
    std::fs::create_dir_all(data(&dirs)).unwrap();
    let file = data(&dirs).join("user.json");
    let leave = |text: &str| {
        let real = real(&file);
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_file(&real);
        private(&real, text).unwrap();
        point(&file, &real);
        real
    };
    leave(&LENT.replace("r1", "r7"));
    library(&NoNet, &dirs, &ring, &mut || true).unwrap();
    assert!(ring.session().unwrap().unwrap().contains("\"r8\""), "gone on from the newest");
    // Another account's is not taken, nor one cut off half way.
    for other in [LENT.replace("r1", "r20").replace("\"7\"", "\"8\""), "{\"refresh_token\":\"r20\"".to_string()] {
        leave(&other);
        library(&NoNet, &dirs, &ring, &mut || true).unwrap();
        assert!(!ring.session().unwrap().unwrap().contains("\"r21\""));
    }
    let real = leave(LENT);
    signed_out(&dirs);
    assert!(nothing_left(&dirs) && !real.exists());
}

#[test]
fn signed_out_only_what_is_installed_is_still_known() {
    let Some(dirs) = device("names") else { return };
    std::fs::create_dir_all(data(&dirs).join("metadata")).unwrap();
    std::fs::write(data(&dirs).join("metadata").join("Tide.json"), "{}").unwrap();
    std::fs::write(data(&dirs).join("aliases.json"), r#"{"Tide":["tide"]}"#).unwrap();
    std::fs::write(data(&dirs).join("installed.json"), "{}").unwrap();
    signed_out(&dirs);
    let left: Vec<_> = std::fs::read_dir(data(&dirs)).unwrap().map(|one| one.unwrap().file_name()).collect();
    assert_eq!(left, ["installed.json"]);
}

#[test]
fn one_app_at_a_time_has_the_session() {
    let Some(dirs) = device("turn") else { return };
    std::fs::create_dir_all(&dirs.config).unwrap();
    let theirs = Turn::wait(&dirs.config.join("epic-sign-in"));
    let ring = Ring::default();
    ring.keep(LENT, 0).unwrap();
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| library(&NoNet, &dirs, &ring, &mut || true));
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!home(&dirs).join("asked").exists(), "asked while another app had the session");
        drop(theirs);
        waiting.join().unwrap().unwrap();
    });
}

#[test]
fn a_file_that_is_not_the_pinned_one_is_not_kept() {
    struct Wrong;
    impl Http for Wrong {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn download(&self, _: &str, to: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            std::fs::write(to, "something else")?;
            Ok("00".into())
        }
    }
    let Some(dirs) = device("pinned") else { return };
    std::fs::remove_file(program(&dirs)).unwrap();
    assert!(matches!(fetch(&Wrong, &dirs, &mut |_, _| true), Err(Error::DigestMismatch { .. })));
    assert_eq!(std::fs::read_dir(home(&dirs)).unwrap().count(), 0);
}

/// The real Legendary and the real Epic, with a code and a session that were made up:
/// `cargo test -p crumpet-fetch-install --lib live_ -- --ignored`.
#[test]
#[ignore]
fn live_the_real_legendary_says_what_epic_refused() {
    let Some(dirs) = device("live") else { return };
    std::fs::remove_file(program(&dirs)).unwrap();
    let http = crumpet_fetch::http::NetHttp::new(None);
    let ring = Ring::default();
    let said = sign_in(&http, &dirs, CODE, &mut || true).unwrap_err().to_string();
    assert!(said.contains("did not know that sign-in"), "{said}");
    assert!(program(&dirs).is_file() && nothing_left(&dirs));
    ring.keep(
        r#"{"refresh_token":"made-up","account_id":"7","displayName":"Ada","expires_at":"1970-01-01T00:00:00.000Z"}"#,
        0,
    )
    .unwrap();
    let said = library(&http, &dirs, &ring, &mut || true).unwrap_err().to_string();
    assert!(said.contains("Sign in to Epic again"), "{said}");
    assert!(nothing_left(&dirs));
}
