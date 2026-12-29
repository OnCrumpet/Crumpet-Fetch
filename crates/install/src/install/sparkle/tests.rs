#![cfg(target_os = "macos")]
use super::*;
use std::os::unix::fs::PermissionsExt;

fn folder(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crumpet-mac-update-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A small app that does nothing, at this version.
fn app(at: &Path, bundle: &str, build: &str) -> PathBuf {
    let path = at.join("Harbor.app");
    std::fs::create_dir_all(path.join("Contents/MacOS")).unwrap();
    let program = path.join("Contents/MacOS/Harbor");
    std::fs::copy("/bin/sleep", &program).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{bundle}</string>\
        <key>CFBundleExecutable</key><string>Harbor</string><key>CFBundleVersion</key><string>{build}</string>\
        <key>SUFeedURL</key><string>https://harbor.example/feed.xml</string>\
        <key>SUPublicEDKey</key><string>AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=</string></dict></plist>"
    );
    std::fs::write(path.join("Contents/Info.plist"), text).unwrap();
    // Packed, as Xcode leaves it.
    run("/usr/bin/plutil", &["-convert", "binary1", path.join("Contents/Info.plist").to_str().unwrap()]);
    run("/usr/bin/codesign", &["--force", "-s", "-", path.to_str().unwrap()]);
    path
}

fn run(program: &str, words: &[&str]) {
    let out = Command::new(program).args(words).output().unwrap();
    assert!(out.status.success(), "{program} {words:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn a_newer_version_takes_the_apps_place_however_it_is_packed() {
    let dir = folder("packed");
    let (new, home) = (dir.join("new"), dir.join("Applications"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&new).unwrap();
    app(&new, "com.example.Harbor", "2");
    std::os::unix::fs::symlink("/Applications", new.join("Applications")).unwrap();
    let packed = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let from = new.to_str().unwrap();
    run("/usr/bin/ditto", &["-c", "-k", "--keepParent", new.join("Harbor.app").to_str().unwrap(), &packed("h.zip")]);
    run("/usr/bin/tar", &["-czf", &packed("h.tar.gz"), "-C", from, "Harbor.app"]);
    run("/usr/bin/hdiutil", &["create", "-srcfolder", from, "-volname", "Harbor", &packed("h.dmg")]);
    for name in ["h.zip", "h.tar.gz", "h.dmg"] {
        let _ = std::fs::remove_dir_all(home.join("Harbor.app"));
        let here = installed_at(&app(&home, "com.example.Harbor", "1")).unwrap();
        put_in_place(Path::new(&packed(name)), &here, "2").unwrap();
        assert_eq!(installed_at(&here.path).unwrap().build, "2", "{name}");
        assert_eq!(names(&home), ["Harbor.app"], "{name}");
        run("/usr/bin/codesign", &["--verify", "--deep", here.path.to_str().unwrap()]);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_app_stays_as_it_is_where_the_download_is_not_what_was_said() {
    let dir = folder("wrong");
    let (new, home) = (dir.join("new"), dir.join("Applications"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&new).unwrap();
    let here = installed_at(&app(&home, "com.example.Harbor", "1")).unwrap();
    let zip = dir.join("h.zip");
    let pack = |bundle: &str, build: &str| {
        let _ = std::fs::remove_file(&zip);
        let _ = std::fs::remove_dir_all(new.join("Harbor.app"));
        let app = app(&new, bundle, build);
        run("/usr/bin/ditto", &["-c", "-k", "--keepParent", app.to_str().unwrap(), zip.to_str().unwrap()]);
    };
    pack("com.example.Another", "2");
    assert!(put_in_place(&zip, &here, "2").is_err());
    pack("com.example.Harbor", "1");
    assert!(put_in_place(&zip, &here, "2").is_err());
    std::fs::write(&zip, "no archive").unwrap();
    assert!(put_in_place(&zip, &here, "2").is_err());
    assert!(put_in_place(&dir.join("h.pkg"), &here, "2").is_err());
    assert_eq!(installed_at(&here.path).unwrap().build, "1");
    assert_eq!(names(&home), ["Harbor.app"], "nothing is left beside it");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_app_that_is_open_is_not_replaced() {
    let dir = folder("open");
    let here = installed_at(&app(&dir, "com.example.Harbor", "1")).unwrap();
    can_be_replaced(&here).unwrap();
    let mut open = Command::new(here.path.join("Contents/MacOS/Harbor")).arg("60").spawn().unwrap();
    let said = can_be_replaced(&here);
    open.kill().unwrap();
    open.wait().unwrap();
    assert_eq!(said.unwrap_err().told("Harbor").summary, "Close Harbor to update it.");
    assert_eq!(names(&dir), ["Harbor.app"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An app Apple signed: what is not Apple's is not taken for a newer version of it.
#[test]
fn an_app_of_a_known_maker_stays_that_makers() {
    let dir = folder("maker");
    let new = app(&dir, "com.example.Harbor", "2");
    let mut here = installed_at(&new).unwrap();
    is_from_the_same(&here, &new).unwrap();
    here.path = PathBuf::from("/System/Applications/Calculator.app");
    assert!(is_from_the_same(&here, &new).is_err());
    assert!(is_from_the_same(&here, &here.path).is_ok());
    std::fs::remove_dir_all(&dir).unwrap();
}
