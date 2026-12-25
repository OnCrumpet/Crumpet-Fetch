//! Against a stand-in for Nile: a short Python program that reads and writes the same files
//! and says the same lines as version 1.2.0's source does.

use super::*;
use crate::test_program::a_program;

pub(crate) const KEPT: &str = r#"{"key":"Atnr|made-up","name":"Ada","serial":"0A1B","user":"amzn1.account.MADEUP"}"#;

const STAND_IN: &str = r#"#!/usr/bin/env python3
import hashlib, json, os, shutil, struct, sys, time
own = os.path.join(os.environ["NILE_CONFIG_PATH"], "nile")
home = os.getcwd()
def at(name): return os.path.join(own, name)
def told(name): return os.path.exists(os.path.join(home, name))
def log(text): print(text, file=sys.stderr, flush=True)
words = sys.argv[1:]
with open(os.path.join(home, "asked"), "a") as asked:
    asked.write(" ".join(words) + " in " + own + "\n")
if not os.path.exists(at("SDK")):
    os.makedirs(at("SDK/Amazon Games Services/Legacy"))
    page = "<html>Not now" if told("busy") else "MZ"
    open(at("SDK/Amazon Games Services/Legacy/FuelSDK_x64.dll"), "w").write(page)
if words[0] == "register":
    if words[words.index("--code") + 1].startswith("AN"):
        log("INFO [AUTH_MANAGER]:\t Registerring a device. ID: 0")
        if told("slow"):
            open(os.path.join(home, "at-amazon"), "w").write("")
            time.sleep(1.2)
        shutil.copy(os.path.join(home, "stored"), at("1bca8290dd2b1dd9d106a71c91a04892.enc"))
        json.dump({"name": "Ada", "user_id": "amzn1.account.MADEUP"}, open(at("current_user.json"), "w"))
        log("INFO [AUTH_MANAGER]:\t Written data to the config")
        if told("slow"):
            # The account's list, which it reads before it ends.
            time.sleep(60)
        sys.exit(0)
    log("ERROR [AUTH_MANAGER]:\t Failed to register a device")
    print("b'secret answer'")
    sys.exit(1)
game = "amzn1.adg.product.0a1b-2c"
if words[0] == "launch":
    here = json.load(open(at("installed.json")))[0]
    print(json.dumps({"command": {"instruction": here["path"] + "/BIN/tide.exe", "arguments": ["-w", "a b"]},
                      "env": {"AMAZON_GAMES_FUEL_ENTITLEMENT_ID": "ent", "AMAZON_GAMES_FUEL_PRODUCT_SKU": "SKU"}}))
    sys.exit(0)
who = json.load(open(at("user.json")))
if who["tokens"]["bearer"]["refresh_token"] == "old":
    log("ERROR [AUTH_MANAGER]:\t Failed to refresh the token <Response [400]>")
    sys.exit(1)
if words[0] == "library":
    if told("no-list"):
        log("ERROR [LIBRARY]:\t There was an error syncing library")
        sys.exit(1)
    json.dump([{"id": "ent", "product": {"id": game, "title": "Tidewater", "sku": "SKU"}}], open(at("library.json"), "w"))
elif words[0] == "auth" and told("no-bye"):
    log("ERROR [AUTH_MANAGER]:\t Failed to deregister a device")
elif words[0] == "auth":
    log("INFO [AUTH_MANAGER]:\t Successfully deregistered a device")
elif words[0] == "install":
    folder = words[words.index("--path") + 1]
    if told("full"):
        log("ERROR [DOWNLOAD]:\t Not enough space available")
        sys.exit(0)
    log("INFO [PROGRESS]:\t = Progress: 0.00 0/5, Running for: 00:00:00, ETA: 00:00:00")
    if told("slow"):
        until = time.time() + 20
        while os.path.exists(at("user.json")) and time.time() < until:
            time.sleep(0.1)
        open(os.path.join(home, "left"), "w").write(str(os.path.exists(at("user.json"))))
        time.sleep(60)
    os.makedirs(os.path.join(folder, "Bin"), exist_ok=True)
    open(os.path.join(folder, "Bin", "Tide.exe"), "w").write("MZ")
    open(os.path.join(folder, "fuel.json"), "w").write("// x\n{\"Main\":{\"WorkingSubdirOverride\": \"Bin\",}}")
    log("INFO [PROGRESS]:\t = Progress: 50.00 3/5, Running for: 00:00:01, ETA: 00:00:01")
    time.sleep(0.6)
    # The first time, one file does not come, and nothing is said of it.
    if told("came") or told("whole"):
        if not told("no-new"):
            open(os.path.join(folder, "data"), "w").write("xyz" if told("new") else "abc")
    open(os.path.join(home, "came"), "w").write("")
    def field(n, b): return bytes([n << 3 | 2, len(b)]) + b
    def file(p, b): return field(2, field(1, p.encode()) + bytes([3 << 3, len(b)]) + field(5, field(2, hashlib.sha256(b).digest())))
    package = field(1, b"main") + file("Bin\\Tide.exe", b"MZ") + file("data", b"xyz" if told("new") else b"abc")
    heading = field(1, b"")
    os.makedirs(at("manifests"), exist_ok=True)
    open(at("manifests/" + game + ".raw"), "wb").write(struct.pack(">I", len(heading)) + heading + field(1, package))
    json.dump([{"id": game, "version": "v1", "path": folder, "size": 5}], open(at("installed.json"), "w"))
"#;

pub(crate) use crate::legendary::tests::NoNet;

/// A device with the stand-in where Nile goes; `None` without a Python to run it.
pub(crate) fn device(name: &str) -> Option<Dirs> {
    let dirs = crate::legendary::tests::device(&format!("nile-{name}"))?;
    std::fs::create_dir_all(home(&dirs)).unwrap();
    a_program(&program(&dirs), STAND_IN);
    let stored = include_bytes!("../../../accounts/tests/fixtures/nile-1.2.0.enc");
    std::fs::write(home(&dirs).join("stored"), stored).unwrap();
    Some(dirs)
}

/// The folders its runs had, all of which are to be gone.
fn nothing_left(dirs: &Dirs) -> bool {
    let asked = std::fs::read_to_string(home(dirs).join("asked")).unwrap();
    let rooms: Vec<&str> = asked.lines().filter_map(|line| line.rsplit_once(" in ")).map(|(_, at)| at).collect();
    let kept = std::fs::read_dir(home(dirs)).unwrap().flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_string();
        name.starts_with(UNPACKED) || name.starts_with(ON_DISK)
    });
    !rooms.is_empty() && rooms.iter().all(|room| !Path::new(room).exists()) && !kept
}

fn signed(code: &str) -> SignedIn {
    SignedIn { code: code.into(), verifier: "v".repeat(43), serial: "0A1B0A1B".into() }
}

#[test]
fn signing_in_answers_what_to_keep_and_leaves_it_nowhere() {
    let Some(dirs) = device("sign-in") else { return };
    let (kept, account) = sign_in(&NoNet, &dirs, &signed("ANabcdefgh"), &mut || true).unwrap();
    assert_eq!(kept, KEPT);
    assert_eq!((account.name.as_str(), account.owned.len()), ("Ada", 1));
    assert!(account.owns_key("0a1b-2c") && nothing_left(&dirs));
    let said = sign_in(&NoNet, &dirs, &signed("XXabcdefgh"), &mut || true).unwrap_err().to_string();
    assert!(said.contains("Try signing in again") && !said.contains("secret"), "{said}");
    let old = KEPT.replace("Atnr|made-up", "old");
    let said = library(&NoNet, &dirs, &old, &mut || true).unwrap_err().to_string();
    assert!(said.contains("Sign in to Amazon again"), "{said}");
    assert!(data(&dirs).join("library.json").is_file());
    assert!(signed_out(&dirs, Some(KEPT)));
    assert!(!data(&dirs).join("library.json").exists() && nothing_left(&dirs));
    // Known to Amazon, and then no list: this device is taken off the account's again.
    let asked = home(&dirs).join("asked");
    std::fs::remove_file(&asked).unwrap();
    std::fs::write(home(&dirs).join("no-list"), "").unwrap();
    assert!(sign_in(&NoNet, &dirs, &signed("ANabcdefgh"), &mut || true).is_err());
    assert!(std::fs::read_to_string(&asked).unwrap().contains("auth --logout") && nothing_left(&dirs));
    // Where Amazon could not be told, the person is.
    std::fs::write(home(&dirs).join("no-bye"), "").unwrap();
    let said = sign_in(&NoNet, &dirs, &signed("ANabcdefgh"), &mut || true).unwrap_err().to_string();
    assert!(said.contains("is on your account's list") && said.contains("Remove \"Amazon Games\""), "{said}");
}

#[test]
fn a_file_nile_left_out_is_asked_for_again() {
    let Some(dirs) = device("again") else { return };
    let folder = dirs.applications.join("Amazon/0a1b-2c");
    let mut far = Vec::new();
    let game = download(&NoNet, &dirs, KEPT, "0a1b-2c", &folder, &mut |done, whole| {
        far.push((done, whole));
        true
    })
    .unwrap();
    assert!(far.contains(&(3, Some(5))), "{far:?}");
    // As the files are spelled on the disk, not as `fuel.json` has it.
    assert_eq!((game.program, game.from), (folder.join("Bin/Tide.exe"), folder.join("Bin")));
    assert_eq!(game.words, ["-w", "a b"]);
    assert!(game.around.contains(&("AMAZON_GAMES_FUEL_DISPLAY_NAME".into(), "Ada".into())));
    assert!(data(&dirs).join("SDK/Amazon Games Services/Legacy/FuelSDK_x64.dll").is_file());
    let asked = std::fs::read_to_string(home(&dirs).join("asked")).unwrap();
    assert_eq!(asked.lines().filter(|line| line.starts_with("install")).count(), 2, "{asked}");
    assert_eq!(noted_at(&dirs, "amzn1.adg.product.0a1b-2c"), Some(folder.clone()));
    assert!(nothing_left(&dirs));
    // A newer version, with a file of the same size. Nile cannot fetch it, says nothing and
    // ends well: the old one is not taken for it, however often it is tried.
    std::fs::write(home(&dirs).join("new"), "").unwrap();
    std::fs::write(home(&dirs).join("no-new"), "").unwrap();
    let old = std::fs::read(data(&dirs).join("manifests/amzn1.adg.product.0a1b-2c.raw")).unwrap();
    let said = download(&NoNet, &dirs, KEPT, "0a1b-2c", &folder, &mut |_, _| true).unwrap_err().to_string();
    assert!(said.contains("did not arrive"), "{said}");
    assert_eq!(std::fs::read(data(&dirs).join("manifests/amzn1.adg.product.0a1b-2c.raw")).unwrap(), old);
    std::fs::remove_file(home(&dirs).join("no-new")).unwrap();
    download(&NoNet, &dirs, KEPT, "0a1b-2c", &folder, &mut |_, _| true).unwrap();
    assert_eq!(std::fs::read_to_string(folder.join("data")).unwrap(), "xyz");
    // An update that stopped half way left another file of that size here, and Amazon has gone
    // back to the version from before: what was noted then says nothing of what is here now.
    let begun = data(&dirs).join("manifests/amzn1.adg.product.0a1b-2c.begun");
    assert!(!begun.exists());
    std::fs::write(&begun, "").unwrap();
    std::fs::write(folder.join("data"), "qrs").unwrap();
    std::fs::write(home(&dirs).join("no-new"), "").unwrap();
    assert!(download(&NoNet, &dirs, KEPT, "0a1b-2c", &folder, &mut |_, _| true).is_err());
    std::fs::remove_file(home(&dirs).join("no-new")).unwrap();
    download(&NoNet, &dirs, KEPT, "0a1b-2c", &folder, &mut |_, _| true).unwrap();
    // No room to bring it up to date: nobody is told to delete a game that works.
    let full = || match download(&NoNet, &dirs, KEPT, "0a1b-2c", &folder, &mut |_, _| true) {
        Err(Error::Told(told)) => told.detail,
        other => panic!("{other:?}"),
    };
    std::fs::write(home(&dirs).join("full"), "").unwrap();
    assert_eq!(full(), "There is not enough room left on this device.");
    std::fs::remove_file(home(&dirs).join("full")).unwrap();
    // Two at once would write the same files.
    let first = Turn::wait(&data(&dirs).join("game-0a1b-2c"));
    let said = download(&NoNet, &dirs, KEPT, "0a1b-2c", &folder, &mut |_, _| true).unwrap_err().to_string();
    assert!(said.contains("already being downloaded"), "{said}");
    drop(first);
    // Removed since: it is no longer taken to be here.
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(noted_at(&dirs, "amzn1.adg.product.0a1b-2c"), None);
    // No room for it is an error, though Nile ends well.
    std::fs::write(home(&dirs).join("full"), "").unwrap();
    assert_eq!(full(), "There is not enough room left on this device.");
    // With part of it here, it says that Nile wants the whole room all the same.
    std::fs::remove_file(data(&dirs).join("installed.json")).unwrap();
    std::fs::write(folder.join("data"), "a").unwrap();
    assert!(full().contains("for the whole game") && full().contains("0a1b-2c"));
}

#[test]
fn amazons_parts_are_kept_only_when_they_are_programs() {
    let Some(dirs) = device("parts") else { return };
    let folder = dirs.applications.join("Amazon/0a1b-2c");
    std::fs::write(home(&dirs).join("busy"), "").unwrap();
    download(&NoNet, &dirs, KEPT, "0a1b-2c", &folder, &mut |_, _| true).unwrap();
    assert!(!data(&dirs).join(SDK).exists(), "a page that says \"not now\" is not one of them");
    std::fs::remove_file(home(&dirs).join("busy")).unwrap();
    download(&NoNet, &dirs, KEPT, "0a1b-2c", &folder, &mut |_, _| true).unwrap();
    assert!(data(&dirs).join("SDK/Amazon Games Services/Legacy/FuelSDK_x64.dll").is_file());
}

#[test]
fn a_sign_in_stopped_half_way_takes_the_device_off_the_account_again() {
    let Some(dirs) = device("stopped-sign-in") else { return };
    std::fs::write(home(&dirs).join("slow"), "").unwrap();
    // Stopped as soon as Amazon is being asked: the answer is waited for all the same.
    let at_amazon = home(&dirs).join("at-amazon");
    let stopped = std::thread::scope(|scope| {
        let one = scope.spawn(|| sign_in(&NoNet, &dirs, &signed("ANabcdefgh"), &mut || !at_amazon.exists()));
        // An app that is closed meanwhile waits for all of that.
        while !at_amazon.exists() && !one.is_finished() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!until_told(std::time::Duration::from_millis(100)));
        one.join().unwrap()
    });
    assert!(matches!(stopped, Err(Error::Cancelled)));
    let asked = std::fs::read_to_string(home(&dirs).join("asked")).unwrap();
    assert!(asked.contains("auth --logout"), "{asked}");
    assert!(nothing_left(&dirs));
}

#[test]
fn what_an_app_that_was_ended_left_is_cleared_away_and_a_run_that_is_going_is_not() {
    let Some(dirs) = device("left") else { return };
    // As an app that was ended leaves it: the folder, and a lock that nobody holds.
    let left = home(&dirs).join(format!("{ON_DISK}1-1"));
    std::fs::create_dir_all(left.join("nile")).unwrap();
    std::fs::write(left.join("nile/current_user.json"), "{}").unwrap();
    std::fs::write(lock_of(&left), "").unwrap();
    let going = Room::open(&dirs, Some(KEPT)).unwrap();
    assert!(!left.exists() && !lock_of(&left).exists());
    signed_out(&dirs, None);
    assert!(going.at("user.json").is_file() && going.unpacked.is_dir());
    let (folder, unpacked) = (going.folder.clone(), going.unpacked.clone());
    drop(going);
    assert!([&folder, &unpacked].iter().all(|gone| !gone.exists() && !lock_of(gone).exists()));
}

#[test]
fn the_sign_in_is_gone_while_a_game_downloads_and_stopping_stops_it() {
    let Some(dirs) = device("stop") else { return };
    std::fs::write(home(&dirs).join("slow"), "").unwrap();
    let left = home(&dirs).join("left");
    let folder = dirs.applications.join("Amazon/0a1b-2c");
    let stopped = download(&NoNet, &dirs, KEPT, "0a1b-2c", &folder, &mut |_, _| {
        std::fs::read_to_string(&left).unwrap_or_default().is_empty()
    });
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert_eq!(std::fs::read_to_string(&left).unwrap(), "False");
    assert!(nothing_left(&dirs));
}

#[test]
fn the_list_of_files_is_read_packed_or_not() {
    // One package with one file, `a/b.exe` of 300 bytes, as Python's `lzma` packs it in each way.
    let plain = b"\x0a\x0e\x12\x0c\x0a\x07a/b.exe\x18\xac\x02";
    let with = |heading: &[u8], rest: &[u8]| [&(heading.len() as u32).to_be_bytes()[..], heading, rest].concat();
    let one = Some(vec![Listed { name: "a/b.exe".into(), size: 300, sha256: None }]);
    assert_eq!(files_in(&with(&[10, 0], plain)), one);
    for packed in [include_bytes!("list.xz").as_slice(), include_bytes!("list.lzma").as_slice()] {
        assert_eq!(files_in(&with(&[10, 2, 8, 1], packed)), one);
    }
    assert_eq!(files_in(&[]), None);
    assert_eq!(files_in(&with(&[10, 2, 8, 1], b"not packed at all")), None);
    assert_eq!(files_in(&[255, 255, 255, 255, 1]), None);
}

#[test]
fn niles_log_is_read_without_its_addresses() {
    assert_eq!(how_far("INFO [PROGRESS]:\t = Progress: 12.50 1000/8000, Running for: 00:00:01"), Some((1000, 8000)));
    assert_eq!(how_far("INFO [PROGRESS]:\t = Downloaded: 1.00 MiB, Written: 1.00 MiB"), None);
    let said = error_in("ERROR [AUTH_MANAGER]:\t Failed to refresh the token https://x.example/?token=secret now");
    assert_eq!(said.as_deref(), Some("Failed to refresh the token now"));
    assert_eq!(started_from(r#"{"WorkingSubdirOverride" : "a\\b", }"#).as_deref(), Some("a\\b"));
    assert_eq!(started_from(r#"{"WorkingSubdirOverride": null}"#), None);
}

/// The real one takes over the sign-in it is given and says how a game starts, with a
/// made-up account and no network: `CRUMPET_NILE` names the program.
#[test]
#[ignore = "needs Nile's own program"]
fn the_real_nile_understands_what_it_is_given() {
    let Some(dirs) = device("real") else { return };
    std::fs::copy(std::env::var("CRUMPET_NILE").unwrap(), program(&dirs)).unwrap();
    let product = "amzn1.adg.product.0a1b-2c";
    let folder = dirs.applications.join("Amazon/0a1b-2c");
    std::fs::create_dir_all(folder.join("Bin")).unwrap();
    std::fs::write(folder.join("Bin/Tide.exe"), "MZ").unwrap();
    let fuel = "// x\n{\"SchemaVersion\":\"1\",\"Main\":{\"Command\":\"bin\\\\tide.exe\",\"Args\":[\"-w\"],}}";
    std::fs::write(folder.join("fuel.json"), fuel).unwrap();
    let list = json!([{ "id": "ent", "product": { "id": product, "title": "Tidewater", "sku": "SKU" } }]);
    put(&data(&dirs).join("library.json"), list.to_string().as_bytes()).unwrap();
    let here = json!([{ "id": product, "version": "v1", "path": folder, "size": 2 }]);
    put(&data(&dirs).join("installed.json"), here.to_string().as_bytes()).unwrap();
    let room = Room::open(&dirs, Some(KEPT)).unwrap();
    let said = well(room.run(&dirs, &["auth", "--status"], &mut quiet(), &mut || true).unwrap()).unwrap();
    assert!(said.contains(r#""Username": "Ada""#), "{said}");
    room.take_sign_in();
    let game = how_to_start(&dirs, &room, product, &folder, "Ada").unwrap();
    assert_eq!((game.program, game.from), (folder.join("Bin/Tide.exe"), folder.clone()));
    assert!(game.around.contains(&("AMAZON_GAMES_FUEL_ENTITLEMENT_ID".into(), "ent".into())));
    drop(room);
    assert!(std::fs::read_dir(home(&dirs))
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().starts_with(UNPACKED)));
}
