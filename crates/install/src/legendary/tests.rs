//! Against a stand-in for Legendary: a short Python program that reads and writes the same
//! files and says the same lines as version 0.21.1's source does.

use super::*;
use crate::test_program::a_program;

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
    print(json.dumps([{"app_name": "Tide", "app_title": "Tidewater", "asset_infos": {"Windows": {"build_version": "1.2"}},
                       "metadata": {"namespace": "0a1b"}, "dlcs": []}]))
elif words[0] == "launch":
    print(json.dumps({"egl_parameters": ["-AUTH_LOGIN=unused", "-AUTH_PASSWORD=once", "-epicusername=Ada B"]}))
elif words[0] == "install" and words[1] == "TideMore":
    log("[cli] INFO: Download size: 1.00 MiB (Compression savings: 1.0%)")
    all = json.load(open(os.path.join(home, "installed.json")))
    all["TideMore"] = {"install_path": all["Tide"]["install_path"], "executable": ""}
    json.dump(all, open(os.path.join(home, "installed.json"), "w"))
elif words[0] == "install" and words[1] == "TideGone":
    log("[cli] ERROR: Could not find that in your library.")
    sys.exit(1)
elif words[0] == "install":
    base, name = words[words.index("--base-path") + 1], words[words.index("--game-folder") + 1]
    folder = os.path.join(base, name)
    os.makedirs(os.path.join(folder, "bin"), exist_ok=True)
    log("[cli] INFO: Download size: 10.00 MiB (Compression savings: 1.0%)")
    log("[DLManager] INFO: = Progress: 50.00% (5/10), Running for 00:00:01, ETA: 00:00:01")
    if os.path.exists(os.path.join(home, "..", "slow")):
        time.sleep(0.8)
        open(os.path.join(home, "..", "left"), "w").write(str(os.path.lexists(user)))
        time.sleep(60)
    open(os.path.join(folder, "bin", "tide.exe"), "w").write("MZ")
    json.dump({"Tide": {"install_path": folder, "executable": "bin/tide.exe", "launch_parameters": "-windowed \"-name=a b\"",
                        "version": "1.2"}}, open(os.path.join(home, "installed.json"), "w"))
"#;

/// A keyring.
#[derive(Default)]
pub(crate) struct Ring(Mutex<Option<String>>);
impl Kept for Ring {
    fn session(&self) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn keep(&self, session: &str) -> Result<()> {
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
    let root = std::env::temp_dir().join(format!("crumpet-legendary-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let programs = std::env::split_paths(&std::env::var_os("PATH")?).collect::<Vec<_>>();
    programs.iter().find(|dir| dir.join("python3").is_file())?;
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
fn signing_in_keeps_the_session_in_the_keyring_and_nowhere_else() {
    let Some(dirs) = device("sign-in") else { return };
    let ring = Ring::default();
    let account = sign_in(&NoNet, &dirs, &ring, CODE, &mut || true).unwrap();
    assert_eq!((account.name.as_str(), account.owned.len()), ("Ada", 1));
    assert!(account.owns_key("0a1b"));
    let kept = ring.session().unwrap().unwrap();
    assert!(kept.contains("\"r2\""), "the list was asked with r1, and Epic gave r2: {kept}");
    assert!(nothing_left(&dirs));
    // A code Epic does not know, while signed out and while signed in.
    let wrong = CODE.replace('0', "f");
    assert!(sign_in(&NoNet, &dirs, &Ring::default(), &wrong, &mut || true).is_err());
    assert!(sign_in(&NoNet, &dirs, &ring, &wrong, &mut || true).is_err());
    assert_eq!(ring.session().unwrap(), Some(kept), "the sign-in there was still stands");
    assert!(nothing_left(&dirs));
    // Something that is no code never reaches the command line.
    assert!(sign_in(&NoNet, &dirs, &ring, "--config-file=/etc/passwd", &mut || true).is_err());
}

#[test]
fn a_session_epic_refuses_is_told_apart_and_no_address_is_repeated() {
    let Some(dirs) = device("refused") else { return };
    assert!(library(&NoNet, &dirs, &Ring::default(), &mut || true)
        .unwrap_err()
        .to_string()
        .contains("Sign in to Epic"));
    let ring = Ring::default();
    ring.keep(r#"{"refresh_token":"old","account_id":"7","displayName":"Ada"}"#).unwrap();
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
    ring.keep(r#"{"refresh_token":"r1","account_id":"7","displayName":"Ada"}"#).unwrap();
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
    ring.keep(r#"{"refresh_token":"r1","account_id":"7","displayName":"Ada"}"#).unwrap();
    let (left, from) = (home(&dirs).join("left"), std::time::Instant::now());
    let folder = dirs.applications.join("Epic").join("Tide");
    let stopped = download(&NoNet, &dirs, &ring, "Tide", "windows", &folder, &mut |_, _| !left.is_file());
    assert!(matches!(stopped, Err(Error::Cancelled)), "{stopped:?}");
    assert!(from.elapsed() < Duration::from_secs(20));
    assert_eq!(std::fs::read_to_string(&left).unwrap(), "False", "no session lay there while it downloaded");
    assert!(ring.session().unwrap().unwrap().contains("\"r2\""));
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
    let said = sign_in(&http, &dirs, &ring, CODE, &mut || true).unwrap_err().to_string();
    assert!(said.contains("did not know that sign-in"), "{said}");
    assert!(program(&dirs).is_file() && ring.session().unwrap().is_none() && nothing_left(&dirs));
    ring.keep(
        r#"{"refresh_token":"made-up","account_id":"7","displayName":"Ada","expires_at":"1970-01-01T00:00:00.000Z"}"#,
    )
    .unwrap();
    let said = library(&http, &dirs, &ring, &mut || true).unwrap_err().to_string();
    assert!(said.contains("Sign in to Epic again"), "{said}");
    assert!(nothing_left(&dirs));
}
