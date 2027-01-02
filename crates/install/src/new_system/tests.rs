use super::*;
use crumpet_fetch::crumpet_os::{Edition, Needs};
use crumpet_fetch::platform::Arch;

fn shrink(why: &str) -> serde_json::Value {
    serde_json::json!({ "why": why, "least": 33 * GB + 1, "most": 200 * GB + 5, "encrypted": true, "files": "btrfs" })
}

/// The disk a Linux runs from, as the installer says it.
fn its_own() -> serde_json::Value {
    serde_json::json!({ "id": "/dev/sda", "seen": "abc", "name": "Made Up 512", "size": 512 * GB, "has": ["Linux"],
        "parts": [{ "uuid": "1" }], "why": "used", "beside": "room", "free": 1_000_000, "other": false,
        "running": { "name": "Fedora Linux 45", "back": 0, "shrink": shrink("") } })
}

fn look(disks: &[serde_json::Value]) -> Look {
    serde_json::from_value(serde_json::json!({ "secure_boot": false, "version": "2027.02.01", "disks": disks }))
        .unwrap()
}

fn changed(mut disk: serde_json::Value, with: serde_json::Value) -> serde_json::Value {
    with.as_object().unwrap().iter().for_each(|(key, value)| disk[key] = value.clone());
    disk
}

#[test]
fn the_system_in_use_can_get_smaller_by_whole_gigabytes_within_what_the_installer_says() {
    let ways = look(&[its_own()]).ways();
    let [Way { how: How::Smaller { least: 34, most: 200, suggested: 100, encrypted: true, system }, .. }] = &ways[..]
    else {
        panic!("{ways:?}")
    };
    assert_eq!(system, "Fedora Linux 45");
}

/// A disk is taken as a whole only if nothing at all is on it.
#[test]
fn a_disk_with_something_on_it_is_never_offered_as_a_whole() {
    let bare = serde_json::json!({ "id": "/dev/sdb", "why": "", "beside": "", "has": [], "parts": [], "other": false,
        "free": 900 * GB, "running": {} });
    assert_eq!(look(std::slice::from_ref(&bare)).ways()[0].how, How::Empty);
    let some = [
        serde_json::json!({ "has": ["Windows"] }),
        serde_json::json!({ "parts": [{}] }),
        serde_json::json!({ "other": true }),
    ];
    for with in some {
        let ways = look(&[changed(bare.clone(), with.clone())]).ways();
        assert!(ways.iter().all(|way| way.how != How::Empty), "{with}");
    }
    for why in ["outside", "locked", "small", "raid", "elsewhere", "something new"] {
        assert!(look(&[changed(bare.clone(), serde_json::json!({ "why": why }))]).ways().is_empty(), "{why}");
    }
    // An empty one comes before taking room away from the system in use.
    let both = look(&[its_own(), bare]).ways();
    assert_eq!((both.len(), &both[0].how), (2, &How::Empty));
}

#[test]
fn where_there_is_no_way_the_reason_is_said() {
    let with = |why: &str, beside: &str| {
        let running = serde_json::json!({ "name": "x", "back": 0, "shrink": shrink(why) });
        look(&[changed(its_own(), serde_json::json!({ "running": running, "beside": beside }))])
    };
    for (why, says) in [("kind", "Btrfs"), ("several", "several disks"), ("room", "too much of its disk")] {
        let look = with(why, "room");
        assert!(look.ways().is_empty() && look.why_none().contains(says), "{why}");
    }
    for beside in ["unclear", "ours", "old", "raid"] {
        let look = with("", beside);
        assert!(look.ways().is_empty() && look.why_none().contains("can't tell"), "{beside}");
    }
    // With room beside it, it need not get smaller.
    let free = with("kind", "").ways();
    assert!(matches!(free[..], [Way { how: How::Room { .. }, .. }]), "{free:?}");
}

#[test]
fn one_that_is_there_can_be_started_again_or_taken_away_and_not_installed_twice() {
    let running = serde_json::json!({ "name": "x", "back": 90 * GB, "shrink": shrink("") });
    let look = look(&[changed(its_own(), serde_json::json!({ "has": ["Linux", "Crumpet OS"], "running": running }))]);
    assert!(look.ways().is_empty());
    let there = look.there().unwrap();
    assert_eq!(there.back, 90);
    let back = Work::Back(there.clone()).request();
    assert_eq!(back, serde_json::json!({ "do": "back", "disk": "/dev/sda", "seen": "abc" }));
    assert_eq!(Work::Next(there).request()["do"], "next");
}

fn installing(way: Way, smaller: u64, language: &str, passphrase: &str) -> serde_json::Value {
    Work::Install { way, smaller, language: language.into(), passphrase: passphrase.into() }.request()
}

#[test]
fn what_is_asked_for_is_what_was_chosen_and_starts_once() {
    let way = look(&[its_own()]).ways().remove(0);
    let asked = installing(way.clone(), 64, "pt-BR", "");
    let expected = serde_json::json!({ "do": "put", "disk": "/dev/sda", "seen": "abc", "how": "beside", "first": "once",
        "shrink": 64 * GB, "language": "pt" });
    assert_eq!(asked, expected);
    // Never more or less than it said, whatever a client sends.
    assert_eq!(installing(way.clone(), 5000, "en", "")["shrink"], 200 * GB);
    assert_eq!(installing(way.clone(), 0, "en", "")["shrink"], 34 * GB);
    assert!(installing(way.clone(), 64, "nl", "").get("language").is_none());
    assert_eq!(installing(way.clone(), 64, "en", "a b\"c")["passphrase"], "a b\"c");
    let empty = installing(Way { how: How::Empty, ..way.clone() }, 64, "en", "");
    assert!(empty["how"] == "whole" && empty["first"] == "once" && empty.get("shrink").is_none());
    let room = installing(Way { how: How::Room { free: 50 }, ..way }, 64, "en", "");
    assert!(room["how"] == "beside" && room.get("shrink").is_none());
}

#[test]
fn a_passphrase_has_what_every_keyboard_has() {
    assert_eq!(passphrase_wrong(""), None);
    assert_eq!(passphrase_wrong("correct horse ~1"), None);
    for wrong in ["short", "Straßenbahn", "two\nlines of it", &"a".repeat(257)] {
        assert!(passphrase_wrong(wrong).is_some(), "{wrong}");
    }
}

#[test]
fn how_far_it_is_is_read_back_and_an_end_without_a_word_is_a_failure() {
    let begun = "{\"doing\":\"put\"}\n{\"at\":\"shrinking\",\"percent\":4}\n{\"at\":\"writing\",\"percent\":10}\n{\"percent\":41}\n";
    let working = State::Working { doing: Doing::Install, at: At::Writing, percent: 41 };
    assert_eq!(read_state(begun, true), Some(working.clone()));
    // (Half a line: it is being written just now.)
    assert_eq!(read_state(&format!("{begun}{{\"perc"), true), Some(working));
    let end = |text: &str, held| match read_state(text, held) {
        Some(State::Ended { end, .. }) => end,
        other => panic!("{other:?}"),
    };
    assert_eq!(end(begun, false), End::Failed { why: String::new(), detail: String::new() });
    let done = format!("{begun}{{\"done\":true,\"notes\":[\"order\"]}}\n{{\"ended\":0}}\n");
    // (Held still by a store that has the installer open.)
    let notes = vec!["order".to_string()];
    assert_eq!(end(&done, true), End::Done { notes: notes.clone() });
    assert!(says(Doing::Install, &End::Done { notes }).1.contains("start menu"));
    let failed = format!("{begun}{{\"failed\":\"shrink\",\"detail\":\"x\"}}\n{{\"ended\":1}}\n");
    assert_eq!(end(&failed, false), End::Failed { why: "shrink".into(), detail: "x".into() });
    let removing = "{\"doing\":\"back\"}\n{\"at\":\"writing\",\"percent\":0}\n";
    let removing = read_state(removing, true);
    assert_eq!(removing, Some(State::Working { doing: Doing::Back, at: At::Working, percent: 0 }), "nothing is copied");
    assert_eq!(read_state("", false), None);
}

/// Its file goes into the store's own folder, in place of an older one, and nothing of the
/// person's own downloads is touched.
#[test]
fn only_the_newest_file_is_kept_and_nothing_else_goes() {
    use crumpet_fetch::http::Http;
    use crumpet_fetch::plan::{Action, InstallPlan};
    struct Web;
    impl Http for Web {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.into()))
        }
        fn download(&self, _: &str, to: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            std::fs::create_dir_all(to.parent().unwrap())?;
            std::fs::write(to, b"12345")?;
            Ok(String::new())
        }
    }
    let root = std::env::temp_dir().join(format!("crumpet-new-system-kept-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (cache, downloads) = (root.join("cache"), root.join("downloads"));
    let dirs = crumpet_fetch::dirs::Dirs {
        cache: cache.clone(),
        downloads: downloads.clone(),
        ..crumpet_fetch::dirs::Dirs::for_current_user()
    };
    let others = [downloads.join("mine.raw.xz"), folder(&cache).join("install-old.raw.xz")];
    for file in &others {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, b"mine").unwrap();
    }
    let asset = crumpet_fetch::model::Asset {
        name: "install-new.raw.xz".into(),
        size: 5,
        url: "https://example.invalid/new".into(),
        digest: None,
        info: None,
        adds_source: None,
        classic: false,
    };
    let plan = InstallPlan { action: Action::NewSystem, verb: "Install".into(), steps: Vec::new(), command: None };
    let outcome = crate::install::execute(&plan, &asset, &Web, &dirs, &|_| unreachable!(), &mut |_, _| true).unwrap();
    assert_eq!(outcome.file, None);
    assert!(others[0].exists() && !others[1].exists());
    let image = Image { file: asset.name, bytes: 5, ..an_image() };
    assert_eq!(fetched(&cache, &image), Some(folder(&cache).join("install-new.raw.xz")));
    assert_eq!(fetched(&cache, &Image { bytes: 6, ..image.clone() }), None);
    // (What another Crumpet app is fetching is that one's.)
    let coming = folder(&cache).join(".install-tv.raw.xz.abc.download");
    std::fs::write(crumpet_fetch::http::resume_file(&coming), b"12").unwrap();
    let turn = crumpet_fetch::turn::Turn::now(&crumpet_fetch::http::resume_tag(&coming)).unwrap();
    forget(&cache);
    assert!(fetched(&cache, &image).is_none() && crumpet_fetch::http::resume_file(&coming).exists());
    drop(turn);
    forget(&cache);
    assert!(!crumpet_fetch::http::resume_file(&coming).exists() && others[0].exists());
    std::fs::remove_dir_all(&root).unwrap();
}

fn an_image() -> Image {
    Image {
        version: "1".into(),
        file: "install-x.raw.xz".into(),
        url: String::new(),
        edition: Edition::Desk,
        arch: Arch::X86_64,
        bytes: 0,
        unpacked: 0,
        sha256: String::new(),
        unpacked_sha256: String::new(),
        needs: Needs { uefi: true, secure_boot: false, memory: 0, beside: 0 },
    }
}

/// The script itself, with stand-ins for what only root can do and for the installer.
#[cfg(target_os = "linux")]
mod script {
    use super::*;
    use std::time::Instant;

    struct Trial {
        folder: PathBuf,
        installer: Installer,
        image: Image,
    }

    impl Drop for Trial {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    impl Trial {
        fn new(name: &str) -> Trial {
            let folder = std::env::temp_dir().join(format!("crumpet-new-system-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(folder.join("room")).unwrap();
            let bytes: Vec<u8> = (0..3_000_000u32).flat_map(u32::to_le_bytes).collect();
            let file = folder.join("system");
            std::fs::write(&file, &bytes).unwrap();
            assert!(Command::new("xz").arg("-0").arg(&file).status().unwrap().success());
            use sha2::{Digest, Sha256};
            let sum = crumpet_fetch::http::hex(&Sha256::digest(&bytes));
            let image = Image { unpacked: bytes.len() as u64, unpacked_sha256: sum, ..an_image() };
            let at = folder.display();
            // (What the real one is reached by, `chroot`, is for root. This is a program too, since
            // no function of the shell can be given a session of its own.)
            let installer = format!(
                "read -r asked
                printf '%s\\n' \"$asked\" >> '{at}/asked'
                case $asked in
                  *look*) echo '{{\"disks\":[],\"secure_boot\":true}}' ;;
                  *) echo '{{\"at\":\"writing\",\"percent\":0}}'
                    until [ -e '{at}/go' ]; do sleep 0.1; done
                    sh -c 'sleep 120 & helper=$!; kill $helper; wait $helper'
                    echo '{{\"done\":true,\"notes\":[]}}' ;;
                esac\n"
            );
            std::fs::write(folder.join("installer"), installer).unwrap();
            let before = format!(
                "state_in='{at}/state'; room='{at}/room'; rules='{at}/rules'; awake=''
                losetup() {{ [ \"$1\" = --detach ] && echo detached >> '{at}/log' || echo /dev/made-up; }}
                udevadm() {{ :; }}
                mount() {{ :; }}
                lsblk() {{ printf '/dev/made-up1 start\\n/dev/made-up2 crumpet-stick\\n'; }}
                chroot() {{ sh '{at}/installer'; }}
                setsid() {{ command setsid --wait sh '{at}/installer'; }}\n"
            );
            let with = vec!["sh".to_string()];
            let installer = Installer { state_in: folder.join("state"), with, before, made_up: None };
            Trial { folder, installer, image }
        }

        fn open(&self) -> Result<Session> {
            self.installer.open(&self.folder.join("system.xz"), &self.image, &mut |_| true)
        }

        fn read(&self, file: &str) -> String {
            std::fs::read_to_string(self.folder.join(file)).unwrap_or_default()
        }

        fn left(&self) -> usize {
            let count = |folder| std::fs::read_dir(self.folder.join(folder)).map_or(0, Iterator::count);
            count("room") + count("rules")
        }

        fn until(&self, what: &dyn Fn() -> bool) {
            let began = Instant::now();
            while !what() {
                assert!(began.elapsed() < Duration::from_secs(20), "it never came");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    fn there() -> There {
        There { disk: "/dev/sda".into(), seen: "abc".into(), back: 1 }
    }

    /// Asked, looked at, begun, and the store closed: it goes on, and says how it ended.
    #[test]
    fn an_installation_goes_on_when_the_store_is_closed_and_is_found_again() {
        let trial = Trial::new("on");
        let mut session = trial.open().unwrap();
        assert!(session.look().unwrap().secure_boot);
        assert_eq!(trial.installer.state(), None);
        // One at a time.
        let second = trial.open().err().unwrap().to_string();
        assert!(second.contains("open already"), "{second}");

        session.start(&Work::Next(there())).unwrap();
        let script = session.running.as_ref().unwrap().child.id() as i32;
        drop(session);
        let working = State::Working { doing: Doing::Next, at: At::Working, percent: 0 };
        trial.until(&|| trial.installer.state() == Some(working.clone()));
        trial.until(&|| trial.read("asked").contains("next"));
        // Neither Ctrl-C, nor the end of a terminal, nor being asked to end stops it.
        // SAFETY: signals to programs this test started.
        unsafe {
            libc::kill(-script, libc::SIGINT);
            libc::kill(-script, libc::SIGHUP);
            libc::kill(-script, libc::SIGTERM);
        }
        std::fs::write(trial.folder.join("go"), b"").unwrap();
        trial.until(&|| !matches!(trial.installer.state(), Some(State::Working { .. })));
        let end = trial.installer.follow(&mut |_| {});
        assert_eq!(end, Some(State::Ended { doing: Doing::Next, end: End::Done { notes: Vec::new() } }));
        assert_eq!(trial.read("asked").lines().last(), Some(r#"{"disk":"/dev/sda","do":"next","seen":"abc"}"#));
        // And then puts its things away, once.
        trial.until(&|| trial.left() == 0 && trial.read("log") == "detached\n");
    }

    /// Ended by force, it could not say so. That is not called going on once somebody opens
    /// the installer again.
    #[test]
    fn one_that_was_ended_by_force_is_over_when_the_next_opens() {
        let trial = Trial::new("force");
        std::fs::create_dir(trial.folder.join("state")).unwrap();
        std::fs::write(trial.folder.join("state/state"), "{\"doing\":\"put\"}\n{\"at\":\"writing\",\"percent\":40}\n")
            .unwrap();
        let session = trial.open().unwrap();
        let end = End::Failed { why: String::new(), detail: String::new() };
        assert_eq!(trial.installer.state(), Some(State::Ended { doing: Doing::Install, end }));
        drop(session);
        // And once this was closed, the next one need not wait for a helper it left.
        trial.until(&|| trial.left() == 0);
        assert!(trial.open().is_ok());
    }

    #[test]
    fn looking_and_going_away_leaves_nothing() {
        let trial = Trial::new("away");
        let mut session = trial.open().unwrap();
        session.look().unwrap();
        assert_eq!(trial.left(), 2, "the folder it unpacks into, and what keeps the desktop from showing it");
        drop(session);
        trial.until(&|| trial.left() == 0 && trial.read("log") == "detached\n");
        assert_eq!(trial.installer.state(), None);
    }

    #[test]
    fn a_file_that_is_not_what_was_signed_is_not_opened() {
        let mut trial = Trial::new("differs");
        let sum = std::mem::replace(&mut trial.image.unpacked_sha256, "0".repeat(64));
        let kept = std::fs::read(trial.folder.join("system.xz")).unwrap();
        let said = trial.open().err().unwrap().to_string();
        assert!(said.contains("isn't what Crumpet OS's makers published"), "{said}");
        // (It goes, so that it can be downloaded again.)
        let file = trial.folder.join("system.xz");
        assert!(!file.exists());
        std::fs::write(&file, kept).unwrap();
        // Nor one that goes on after what was said of its size.
        trial.image.unpacked_sha256 = sum;
        trial.image.unpacked -= 1;
        let said = trial.open().err().unwrap().to_string();
        assert!(said.contains("isn't what Crumpet OS's makers published"), "{said}");
        trial.until(&|| trial.left() == 0);
        assert_eq!(trial.read("log"), "");
    }

    /// While it unpacks, which takes minutes, the person can go away.
    #[test]
    fn going_away_while_it_unpacks_ends_it() {
        let mut trial = Trial::new("slow");
        trial.installer.before.push_str("xz() { while :; do head -c 500000 /dev/zero || exit; sleep 0.1; done; }\n");
        let end = trial.installer.open(&trial.folder.join("system.xz"), &trial.image, &mut |percent| percent == 0);
        assert!(matches!(end.err(), Some(Error::Cancelled)));
        trial.until(&|| trial.left() == 0);
    }

    /// Or while the password is asked for, and that question does not stay behind.
    #[test]
    fn going_away_while_the_password_is_asked_for_ends_that_too() {
        let mut trial = Trial::new("asking");
        trial.installer.before = format!("echo $$ > '{}/asking'; exec sleep 30\n", trial.folder.display());
        let asking = || trial.read("asking").trim().to_string();
        let end = trial.installer.open(&trial.folder.join("system.xz"), &trial.image, &mut |_| asking().is_empty());
        assert!(matches!(end.err(), Some(Error::Cancelled)));
        let it = Path::new("/proc").join(asking());
        trial.until(&|| !it.exists());
    }

    /// Newer versions of systemd-run put variables into what they start: seen with 262, where
    /// a good file was called a wrong one.
    #[test]
    fn a_script_that_something_changed_on_the_way_does_nothing() {
        assert_eq!(as_it_is("     --expand-environment=BOOL    Control expansion"), Some("--expand-environment=no"));
        assert_eq!(as_it_is("     --no-block   Do not wait"), None);

        let trial = Trial::new("changed");
        let mut changed = format!("{}{SCRIPT}", trial.installer.before);
        while let Some(at) = changed.find("${") {
            let end = at + changed[at..].find('}').unwrap();
            changed.replace_range(at..=end, "");
        }
        let said = Command::new("sh").args(["-c", &changed, "crumpet", "x", "1", "y"]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), r#"{"failed":"open"}"#);
        assert!(trial.left() == 0 && !trial.folder.join("state").exists());
    }

    /// On a TV the store asks for the password itself, as the system's box takes no remote.
    #[test]
    fn the_password_is_asked_for_by_what_the_client_says() {
        let trial = Trial::new("elevate");
        let asks = trial.folder.join("asks");
        let script = format!("#!/bin/sh\necho \"$@\" > '{}/asked'\nexit 126\n", trial.folder.display());
        crate::test_program::a_program(&asks, &script);
        let end = Installer::here(&asks).open(Path::new("x"), &trial.image, &mut |_| true);
        assert!(end.err().unwrap().to_string().contains("wasn't given"));
        assert!(trial.read("asked").contains("unshare --mount"));
        // Given the right password, what fails after it is not called a wrong one.
        for what in ["false", "/nowhere/to/be/found"] {
            crate::test_program::a_program(&asks, &format!("#!/bin/sh\nexec \"$1\" \"$2\" \"$3\" \"$4\" {what}\n"));
            let end = Installer::here(&asks).open(Path::new("x"), &trial.image, &mut |_| true);
            let said = end.err().unwrap().to_string();
            assert!(said.contains("couldn't be opened"), "{what}: {said}");
        }
    }

    #[test]
    fn a_password_that_was_not_given_is_said() {
        let mut trial = Trial::new("password");
        for (code, says) in
            [(126, "wasn't given"), (127, "wasn't accepted"), (1, "wasn't accepted"), (5, "couldn't be opened")]
        {
            trial.installer.before = format!("exit {code}\n");
            assert!(trial.open().err().unwrap().to_string().contains(says), "{code}");
        }
    }
}

#[test]
fn the_demo_goes_through_all_of_it() {
    let installer = Installer::made_up();
    let mut session = installer.open(Path::new("x"), &an_image(), &mut |_| true).unwrap();
    let way = session.look().unwrap().ways().remove(0);
    assert!(matches!(way.how, How::Smaller { least: 33, most: 288, .. }));
    let work = Work::Install { way, smaller: 100, language: "en".into(), passphrase: String::new() };
    session.start(&work).unwrap();
    let mut parts = Vec::new();
    installer.follow(&mut |state| {
        if let State::Working { at, .. } = state {
            parts.push(*at);
        }
    });
    parts.dedup();
    assert_eq!(parts, [At::Shrinking, At::Writing, At::Checking, At::Starting]);
    assert!(matches!(installer.state(), Some(State::Ended { end: End::Done { .. }, .. })));
    // It is there then, and can go again.
    assert!(installer.starts_anew() && installer.state().is_none());
    let there = session.look().unwrap().there().unwrap();
    assert_eq!(there.back, 100);
    session.start(&Work::Back(there)).unwrap();
    installer.follow(&mut |_| {});
    assert!(session.look().unwrap().there().is_none());
}
