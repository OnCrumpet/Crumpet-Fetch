//! The `crumpet-fetch` binary, run as a user would run it, against the demo catalog.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A throw-away home directory, so tests never touch real settings or downloads.
fn home() -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("crumpet-fetchtest-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Config locations differ per OS; look the file up instead of assuming one.
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find(&path, name) {
                return Some(found);
            }
        } else if path.file_name().is_some_and(|n| n == name) {
            return Some(path);
        }
    }
    None
}

fn run_in(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_crumpet-fetch"))
        .args(args)
        .env("HOME", home)
        .env("CRUMPET_NO_OPEN", "1")
        .env("USERPROFILE", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("XDG_DOWNLOAD_DIR", home.join("downloads"))
        .env("APPDATA", home.join("config"))
        .env("LOCALAPPDATA", home.join("cache"))
        .env_remove("GITHUB_TOKEN")
        .output()
        .unwrap()
}

fn out(args: &[&str]) -> String {
    let output = run_in(&home(), args);
    assert!(output.status.success(), "{args:?} failed: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn help_and_bad_usage() {
    let help = out(&["--help"]);
    for command in ["device", "discover", "search", "show", "install", "library", "updates", "classify"] {
        assert!(help.contains(command), "help mentions {command}");
    }
    let none = run_in(&home(), &[]);
    assert_eq!(none.status.code(), Some(2));
    let bad = run_in(&home(), &["--as", "amiga", "device"]);
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("unknown platform"));
    assert_eq!(out(&["--list-platforms"]).lines().count(), 21);
}

#[test]
fn device_describes_the_chosen_machine() {
    let arch = out(&["--demo", "--as", "linux-x64-arch", "device"]);
    assert!(arch.starts_with("Linux · x86_64"));
    assert!(arch.contains("pacman packages"));
    assert!(arch.contains("GitHub, Flathub, Codeberg, AUR"));
    let windows = out(&["--demo", "--as", "windows-arm64", "device"]);
    assert!(windows.contains("x86_64, x86 (32-bit)"), "emulated architectures are listed");
    assert!(!windows.contains("AUR"));
    // Whatever this machine is, detection produces something.
    assert!(out(&["--demo", "device"]).contains("Operating system"));
}

#[test]
fn discover_and_search_are_filtered() {
    let tv = out(&["--demo", "--as", "android-tv", "discover"]);
    assert!(tv.starts_with("Made for TV"));
    assert!(!tv.contains("lumen"), "desktop apps are not listed on a TV");

    let mac = out(&["--demo", "--as", "macos-arm64", "search", "monitor"]);
    assert!(mac.contains("github:barley/barley"));
    assert!(!mac.contains("winspect"));
    assert!(mac.contains("1 more matched but have no files for this machine"));

    let none = out(&["--demo", "--as", "android-arm64", "search", "monitor"]);
    assert!(none.contains("Nothing installable on Android"));
}

#[test]
fn show_explains_offers_and_hidden_files() {
    let shown = out(&["--demo", "--as", "windows-arm64", "show", "github:lumen-labs/lumen"]);
    let first = shown.lines().find(|l| l.starts_with('*')).unwrap();
    assert!(first.contains("Lumen-0.19.2-arm64-Setup.exe"), "{first}");
    assert!(shown.contains("note: Runs through Windows' x86_64 emulation"));
    assert!(shown.contains("Built for macOS"));
    assert!(!shown.contains("checksums.txt"));

    // A link works as an id.
    let by_link = out(&["--demo", "--as", "linux-x64-debian", "show", "https://github.com/lumen-labs/lumen"]);
    assert!(by_link.contains("$ sudo apt install ./lumen_0.19.2_amd64.deb"));

    let bad = run_in(&home(), &["--demo", "show", "not an id"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("is not an app id"));
    let missing = run_in(&home(), &["--demo", "show", "github:nobody/nothing"]);
    assert!(!missing.status.success());
}

#[test]
fn install_then_library_then_updates() {
    let home = home();
    let installed = run_in(&home, &["--demo", "--as", "linux-x64-fedora", "install", "github:tidewave/tidewave", "2"]);
    assert!(installed.status.success(), "{}", String::from_utf8_lossy(&installed.stderr));
    let stdout = String::from_utf8_lossy(&installed.stdout);
    assert!(stdout.contains("Checksum verified. Installed to"), "{stdout}");
    assert!(home.join("Applications").join("Tidewave-3.4.0-x86_64.AppImage").is_file());

    let library = String::from_utf8(run_in(&home, &["--demo", "library"]).stdout).unwrap();
    assert!(library.contains("github:tidewave/tidewave") && library.contains("v3.4.0") && library.contains("AppImage"));

    let current = String::from_utf8(run_in(&home, &["--demo", "updates"]).stdout).unwrap();
    assert!(current.contains("up to date"));

    // Pretend an older version is installed.
    let state = find(&home, "demo-library.json").expect("the library was saved somewhere under the home directory");
    let text = std::fs::read_to_string(&state).unwrap().replace("v3.4.0", "v3.0.0");
    std::fs::write(&state, text).unwrap();
    let outdated = String::from_utf8(run_in(&home, &["--demo", "updates"]).stdout).unwrap();
    assert!(outdated.contains("update available: v3.4.0"), "{outdated}");

    let no_option = run_in(&home, &["--demo", "install", "github:tidewave/tidewave", "99"]);
    assert!(!no_option.status.success());
    let not_here = run_in(&home, &["--demo", "--as", "linux-x64-debian", "install", "github:winspect/winspect"]);
    assert!(!not_here.status.success());
    assert!(String::from_utf8_lossy(&not_here.stderr).contains("None of the files"));
}

#[test]
fn doctor_checks_sources_and_the_featured_list() {
    for preset in [
        "linux-x64-debian",
        "linux-x64-arch",
        "linux-x64-alpine",
        "windows-arm64",
        "macos-arm64",
        "android-arm64",
        "android-tv",
    ] {
        let report = out(&["--demo", "--as", preset, "doctor"]);
        assert!(report.contains("All checks passed."), "{preset}:\n{report}");
        assert!(!report.contains("FAIL"), "{preset}:\n{report}");
        assert!(report.contains("featured apps"));
    }
    let debian = out(&["--demo", "--as", "linux-x64-debian", "doctor"]);
    assert!(debian.contains("would install tidewave_3.4.0_amd64.deb (Debian package · x86_64)"), "{debian}");
    let tv = out(&["--demo", "--as", "android-tv", "doctor"]);
    assert!(tv.contains("APK · arm64 · TV"), "{tv}");
}

#[test]
fn an_empty_library_says_what_to_do() {
    assert!(out(&["--demo", "library"]).contains("Nothing here yet"));
}

#[test]
fn classify_explains_a_file_name() {
    let apk = out(&["--demo", "--as", "linux-x64-debian", "classify", "app-arm64-v8a.apk"]);
    assert!(apk.contains("APK") && apk.contains("Incompatible (Built for Android)"));
    let sums = out(&["--demo", "classify", "SHA256SUMS"]);
    assert!(sums.contains("not an installable file"));
}

#[test]
fn a_library_moves_between_devices_with_export_and_import() {
    let old = home();
    let installed = run_in(&old, &["--demo", "--as", "linux-x64-debian", "install", "github:kestrel-sh/kestrel"]);
    assert!(installed.status.success(), "{}", String::from_utf8_lossy(&installed.stderr));
    let file = old.join("backup.json");
    let file = file.to_str().unwrap();
    assert!(run_in(&old, &["--demo", "export", file]).status.success());
    let text = std::fs::read_to_string(file).unwrap();
    assert!(text.contains("github:kestrel-sh/kestrel") && text.contains("crumpet_backup"));

    let new = home();
    let imported = run_in(&new, &["--demo", "import", file]);
    assert!(String::from_utf8_lossy(&imported.stdout).contains("Added 1 to the library"));
    let library = run_in(&new, &["--demo", "library"]);
    assert!(String::from_utf8_lossy(&library.stdout).contains("github:kestrel-sh/kestrel"));

    let bad = run_in(&new, &["--demo", "import", "/nowhere/at/all.json"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("couldn't read"));
}

/// An older version in the library is upgraded as the app would (the file it replaces
/// taken away), and a removed app leaves the library with the file the store placed.
/// (As an Arch computer, where the demo's best file is an AppImage, whatever runs it.)
#[cfg(target_os = "linux")]
#[test]
fn upgrade_then_remove() {
    let home = home();
    let installed = run_in(&home, &["--demo", "--as", "linux-x64-arch", "install", "github:tidewave/tidewave"]);
    assert!(installed.status.success(), "{}", String::from_utf8_lossy(&installed.stderr));
    // As if it had been installed a version ago.
    let state = find(&home, "demo-library.json").expect("the library");
    let placed = find(&home, "Tidewave-3.4.0-x86_64.AppImage").expect("the placed file");
    let older = placed.with_file_name("Tidewave-3.3.0-x86_64.AppImage");
    std::fs::rename(&placed, &older).unwrap();
    let text =
        std::fs::read_to_string(&state).unwrap().replace("v3.4.0", "v3.3.0").replace("3.4.0-x86_64", "3.3.0-x86_64");
    std::fs::write(&state, text).unwrap();

    let upgraded = run_in(&home, &["--demo", "--as", "linux-x64-arch", "upgrade"]);
    let said = String::from_utf8_lossy(&upgraded.stdout);
    assert!(upgraded.status.success() && said.contains("v3.3.0 → v3.4.0") && said.contains("1 updated"), "{said}");
    assert!(placed.is_file() && !older.exists(), "the new file in place of the old");
    let again = run_in(&home, &["--demo", "--as", "linux-x64-arch", "upgrade"]);
    assert!(String::from_utf8_lossy(&again.stdout).contains("Everything is up to date."));
    let unknown = run_in(&home, &["--demo", "--as", "linux-x64-arch", "upgrade", "github:no/such"]);
    assert!(!unknown.status.success());

    let removed = run_in(&home, &["--demo", "--as", "linux-x64-arch", "remove", "github:tidewave/tidewave"]);
    assert!(removed.status.success() && !placed.exists(), "{}", String::from_utf8_lossy(&removed.stdout));
    assert!(String::from_utf8_lossy(&run_in(&home, &["--demo", "--as", "linux-x64-arch", "library"]).stdout)
        .contains("Nothing here yet"));
    assert!(
        !run_in(&home, &["--demo", "--as", "linux-x64-arch", "remove", "github:tidewave/tidewave"]).status.success(),
        "not there any more"
    );
}

/// What the app checks or asks about before an update is not passed over here: it is left
/// to the app, and said.
#[test]
fn an_update_that_needs_the_apps_checks_is_left_to_it() {
    let (home, arch) = (home(), ["--demo", "--as", "linux-x64-arch"]);
    let run = |args: &[&str]| {
        let ran = run_in(&home, &[&arch[..], args].concat());
        (ran.status.success(), String::from_utf8_lossy(&ran.stdout).into(), String::from_utf8_lossy(&ran.stderr).into())
    };
    assert!(run(&["install", "github:tidewave/tidewave"]).0);
    let state = find(&home, "demo-library.json").expect("the library");
    let kept = home.join("Tidewave.AppImage");
    let library = serde_json::json!({ "library": [
        { "id": "github:OnCrumpet/Crumpet-Store", "name": "Crumpet Market", "version": "v0.1.0" },
        { "id": "aur:lumen-bin", "name": "Lumen", "version": "0.1.0-1", "seen": { "publisher": "heron" } },
        { "id": "github:tidewave/tidewave", "name": "Tidewave", "version": "v3.3.0", "found_at": kept },
    ]});
    std::fs::write(&state, library.to_string()).unwrap();

    for id in ["github:OnCrumpet/Crumpet-Market", "github:OnCrumpet/Crumpet-Store"] {
        let (went, _, why): (bool, String, String) = run(&["install", id]);
        assert!(!went && why.contains("open it to update it"), "{why}");
    }
    let (went, _, why) = run(&["upgrade", "github:OnCrumpet/Crumpet-Store"]);
    assert!(!went && why.contains("open it to update it"), "{why}");

    let (went, said, why) = run(&["upgrade"]);
    assert!(
        !went && why.contains("new maintainer, ostrich. It was heron") && why.contains("install aur:lumen-bin"),
        "{why}"
    );
    assert!(said.contains("Tidewave.AppImage where you keep it") && said.contains("0 updated"), "{said}");
    assert!(!kept.exists());
}

#[test]
fn a_slip_in_the_settings_file_costs_nothing_written_there() {
    let home = home();
    let repos = |args: &[&str]| run_in(&home, &[&["repos"], args].concat());
    assert!(repos(&["off", "izzyondroid"]).status.success());
    let file = find(&home, "settings.json").expect("the settings");
    let slip = r#"{"country": "NZ", "include_prereleases": true,}"#;
    std::fs::write(&file, slip).unwrap();
    let refused = repos(&["on", "izzyondroid"]);
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success() && why.contains("nothing was changed") && why.contains("settings.json"), "{why}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), slip);

    std::fs::write(&file, slip.replace(",}", "}")).unwrap();
    assert!(repos(&["on", "izzyondroid"]).status.success());
    let now: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!((now["country"].as_str(), now["repositories"]["switched"][0][1].as_bool()), (Some("NZ"), Some(true)));
}

/// The command finds and shows what Family mode allows, like every Crumpet app, and changes
/// nothing about it.
#[test]
fn family_mode_holds_in_the_command_too() {
    const REEL: &str = "flathub:org.reelstudio.Reel";
    let home = home();
    let run = |args: &[&str]| {
        let output = run_in(&home, &[&["--demo", "--as", "linux-x64-debian"], args].concat());
        let said = [output.stdout, output.stderr].map(|said| String::from_utf8(said).unwrap()).concat();
        (output.status.success(), said)
    };
    assert!(run(&["search", "reel"]).1.contains(REEL) && run(&["show", REEL]).0, "rated Teen");
    // Where the library is, on whichever system: found by having one made.
    assert!(run(&["install", "github:kestrel-sh/kestrel"]).0);
    let library = find(&home, "demo-library.json").unwrap();
    let file = library.with_file_name("demo-family.json");
    let chosen = r#"{"family_mode":true,"family_age":12}"#;
    std::fs::write(&file, chosen).unwrap();
    for command in [&["search", "reel"][..], &["discover"]] {
        let (fine, said) = run(command);
        assert!(fine && !said.contains(REEL), "{command:?}: {said}");
    }
    for command in [&["show", REEL][..], &["install", REEL], &["archive", "reel"]] {
        let (fine, said) = run(command);
        assert!(!fine && said.contains("Family mode"), "{command:?}: {said}");
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), chosen);
    assert!(run(&["library"]).0);
}

/// A made-up web server on this device, whose files the test changes. Each request is
/// answered with the file of that name.
fn server(files: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for talk in listener.incoming() {
            let mut talk = talk.unwrap();
            let mut asked = [0u8; 4096];
            let read = talk.read(&mut asked).unwrap_or(0);
            let asked = String::from_utf8_lossy(&asked[..read]).to_string();
            let name = asked.split_whitespace().nth(1).unwrap_or("").trim_start_matches('/').to_string();
            let (status, body) = match files.lock().unwrap().get(&name) {
                Some(body) => ("200 OK", body.clone()),
                None => ("404 Not Found", String::new()),
            };
            let head = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
            let _ = talk.write_all((head + &body).as_bytes());
        }
    });
    at
}

#[test]
fn a_signed_store_is_added_checked_and_taken_out_with_all_that_was_kept_of_it() {
    use crumpet_fetch::source::signed;
    let files = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let at = server(files.clone());
    let home = home();
    let store = |args: &[&str]| {
        let done = run_in(&home, &[&["store"], args].concat());
        let said = String::from_utf8_lossy(&done.stdout).to_string() + &String::from_utf8_lossy(&done.stderr);
        (done.status.success(), said)
    };
    let (secret, _) = signed::new_key().unwrap();
    let publish = |category: &str, token: &str| {
        let list = format!(
            r#"{{"apps":[{{"id":"gauge","name":"Gauge","categories":["{category}"],
                "releases":[{{"version":"1","files":[{{"url":"gauge.zip","sha256":"{}"}}]}}]}}]}}"#,
            "ab".repeat(32)
        );
        let file = format!(
            r#"{{"name":"Workshop","apps":[{{"url":"apps.json"}}],
                "live":{{"sign_in":{{"device":"device","token":"{token}","client_id":"c"}}}}}}"#
        );
        let (file, sig) = signed::publish(&[&secret], &file, |_| Some(list.clone().into_bytes())).unwrap();
        let mut files = files.lock().unwrap();
        files.extend([("s.json".into(), file), ("s.json.sig".into(), sig), ("apps.json".into(), list)]);
    };
    let address = format!("{at}/s.json");
    publish("nonsense", "https://elsewhere.example/token");
    let (_, said) = store(&["check", &address]);
    assert!(said.contains("no category") && said.contains("another server") && said.contains("2 to look at"), "{said}");
    // Mended and published, it is not judged by the copy from a moment ago.
    publish("utilities", "token");
    let (_, said) = store(&["check", &address]);
    assert!(said.contains("Nothing wrong was found"), "{said}");

    // So for a plain list.
    for apps in [1, 2] {
        let app =
            |n| format!(r#"{{"id":"a{n}","name":"A","releases":[{{"version":"1","files":[{{"url":"a.zip"}}]}}]}}"#);
        let list = (0..apps).map(app).collect::<Vec<_>>().join(",");
        files.lock().unwrap().insert("plain.json".into(), format!(r#"{{"apps":[{list}]}}"#));
        let (_, said) = store(&["check", &format!("{at}/plain.json")]);
        assert!(said.contains(&format!("Apps:        {apps}")), "{said}");
    }

    let (added, said) = store(&["add", &address]);
    assert!(added, "{said}");
    assert!(String::from_utf8_lossy(&run_in(&home, &["show", "own:workshop/gauge"]).stdout).contains("Gauge"));
    let kept = |name: &str| find(&home, name);
    assert!(kept("manifest.json").is_some());
    let (removed, said) = store(&["remove", "Workshop"]);
    assert!(removed, "{said}");
    assert!(kept("manifest.json").is_none());
    let _ = std::fs::remove_dir_all(home);
}

/// What is wrong with a plugin's file is said, and one that people shared is looked at.
/// (Of the made-up ones: the real ones are at GitHub.)
#[test]
fn a_plugin_is_listed_looked_at_and_checked() {
    let all = out(&["--demo", "plugin"]);
    assert!(all.contains("Workshop tools") && all.contains("Left out: quick-tools"), "{all}");
    let one = out(&["--demo", "plugin", "look", "example-tomas/workshop"]);
    assert!(one.contains("Workshop tools, by") && one.contains("plugin add example-tomas/workshop"), "{one}");
    let home = home();
    let file = home.join("crumpet-plugin.json");
    let check = |text: &str| {
        std::fs::write(&file, text).unwrap();
        run_in(&home, &["plugin", "check", file.to_str().unwrap()])
    };
    let fine = r#"{"format":1,"type":"source","name":"Tools","summary":"For the bench","source":"apps.json"}"#;
    assert!(check(fine).status.success());
    let wrong = check(&fine.replace("apps.json", ""));
    assert!(!wrong.status.success() && String::from_utf8_lossy(&wrong.stderr).contains("where its apps are"));
    // One that was added stays known as a plugin, also after another is taken out: as one,
    // it is not read from this device, where a list the person gave the address of may be.
    let files = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let at = server(files.clone());
    let apps = r#"{"apps":[{"id":"gauge","name":"Gauge","releases":[{"version":"1","files":[{"url":"a.zip"}]}]}]}"#;
    files.lock().unwrap().insert("apps.json".into(), apps.into());
    assert!(run_in(&home, &["repos", "off", "izzyondroid"]).status.success());
    let settings = find(&home, "settings.json").unwrap();
    for (kind, shown) in [("", true), ("source", false), ("recipes", false)] {
        let lists = format!(
            r#"{{"stores":{{"lists":[{{"name":"Tools","url":"{at}/apps.json","key":"","plugin":"{kind}"}},
                {{"name":"Other","url":"https://b.example/x.json"}}]}}}}"#
        );
        std::fs::write(&settings, lists).unwrap();
        assert!(run_in(&home, &["store", "remove", "Other"]).status.success());
        let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
        assert_eq!(kept["stores"]["lists"][0]["plugin"].as_str().unwrap_or(""), kind);
        let show = run_in(&home, &["show", "own:tools/gauge"]);
        let said = String::from_utf8_lossy(&show.stdout).to_string() + &String::from_utf8_lossy(&show.stderr);
        assert_eq!(said.contains("Gauge"), shown, "{kind}: {said}");
    }
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn of_two_stores_of_one_name_neither_is_taken_out_by_it() {
    let home = home();
    assert!(run_in(&home, &["repos", "off", "izzyondroid"]).status.success());
    let file = find(&home, "settings.json").unwrap();
    let two = r#"{"stores":{"lists":[
        {"name":"Teapot","url":"https://a.example/apps.json","key":""},
        {"name":"Teapot","url":"https://b.example/apps.json","key":""}]}}"#;
    std::fs::write(&file, two).unwrap();
    let remove = |name: &str| run_in(&home, &["store", "remove", name]);
    let refused = remove("Teapot");
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success() && why.contains("several stores"), "{why}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), two);
    assert!(remove("https://a.example/apps.json").status.success());
    let left = String::from_utf8(run_in(&home, &["store"]).stdout).unwrap();
    assert!(left.contains("b.example") && !left.contains("a.example"), "{left}");
    let _ = std::fs::remove_dir_all(home);
}

/// Flatpak is told of a store only where the settings can keep it.
#[cfg(target_os = "linux")]
#[test]
fn where_the_settings_cannot_be_written_flatpak_is_told_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let home = home();
    assert!(run_in(&home, &["repos", "off", "izzyondroid"]).status.success());
    let settings = find(&home, "settings.json").unwrap();
    let (bin, log) = (home.join("bin"), home.join("asked"));
    std::fs::create_dir_all(&bin).unwrap();
    let flatpak = bin.join("flatpak");
    std::fs::write(&flatpak, format!("#!/bin/sh\necho \"$*\" >> '{}'\n", log.display())).unwrap();
    std::fs::set_permissions(&flatpak, std::fs::Permissions::from_mode(0o755)).unwrap();
    let repo = home.join("teapot.flatpakrepo");
    let key = "mDMEay0BmBYJKwYBBAHaRw8BAQdAH5kH2dnZgAjF2tNPkyTQkUOv9K2daVaIE0x/XoelZPc=";
    std::fs::write(&repo, format!("[Flatpak Repo]\nTitle=Teapot\nUrl=https://a.example/repo\nGPGKey={key}\n")).unwrap();
    let add = || {
        Command::new(env!("CARGO_BIN_EXE_crumpet-fetch"))
            .args(["store", "add", repo.to_str().unwrap()])
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .output()
            .unwrap()
    };
    std::fs::write(&settings, "{,}").unwrap();
    let refused = add();
    assert!(!refused.status.success() && String::from_utf8_lossy(&refused.stderr).contains("nothing was changed"));
    let told = || std::fs::read_to_string(&log).unwrap_or_default().contains("remote-add");
    assert!(!told());
    std::fs::write(&settings, "{}").unwrap();
    let added = add();
    assert!(added.status.success() && told(), "{}", String::from_utf8_lossy(&added.stderr));
    let _ = std::fs::remove_dir_all(home);
}

/// Taking a store out takes the sign-in too, unless another Crumpet app here has the
/// store. (On Linux, where the test can be sure of not reaching a real keyring.)
#[cfg(target_os = "linux")]
#[test]
fn a_store_that_is_taken_out_takes_its_sign_in_along() {
    use crumpet_fetch::source::signed;
    let files = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let at = server(files.clone());
    let home = home();
    let store = |args: &[&str]| {
        let done = Command::new(env!("CARGO_BIN_EXE_crumpet-fetch"))
            .arg("store")
            .args(args)
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nowhere")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stdout).to_string() + &String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{said}");
        said
    };
    let (secret, key) = signed::new_key().unwrap();
    let list = format!(
        r#"{{"apps":[{{"id":"a","name":"A","releases":[{{"version":"1","files":[{{"url":"a.zip","sha256":"{}"}}]}}]}}]}}"#,
        "ab".repeat(32)
    );
    let file = r#"{"name":"Workshop","apps":[{"url":"apps.json"}],"live":{"sign_in":{"device":"device","token":"token","client_id":"c"}}}"#;
    let (file, sig) = signed::publish(&[&secret], file, |_| Some(list.clone().into_bytes())).unwrap();
    let code = format!(r#"{{"device_code":"d","user_code":"ABCD","verification_uri":"{at}/code","interval":1}}"#);
    files.lock().unwrap().extend([
        ("s.json".into(), file),
        ("s.json.sig".into(), sig),
        ("apps.json".into(), list),
        ("device".into(), code),
        ("token".into(), r#"{"access_token":"open-sesame"}"#.into()),
    ]);
    let address = format!("{at}/s.json");
    let secrets =
        || find(&home, "secrets.json").and_then(|file| std::fs::read_to_string(file).ok()).unwrap_or_default();
    let learned = || home.join(format!("config/crumpet/stores/{}.json", signed::id(&address, &key))).exists();

    store(&["add", &address]);
    assert!(store(&["sign-in", "Workshop"]).contains("Signed in to Workshop"));
    assert!(secrets().contains("open-sesame") && learned());
    // Another app here has it too: what is kept is for both.
    let other = home.join("config/crumpet/another/settings.json");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, format!(r#"{{"stores":[{{"url":"{address}","key":"{key}"}}]}}"#)).unwrap();
    assert!(store(&["remove", "Workshop"]).contains("another Crumpet app here has it too"));
    assert!(secrets().contains("open-sesame") && learned());

    std::fs::remove_file(other).unwrap();
    store(&["add", &address]);
    store(&["remove", "Workshop"]);
    assert!(!secrets().contains("open-sesame") && !learned(), "{}", secrets());
    let _ = std::fs::remove_dir_all(home);
}
