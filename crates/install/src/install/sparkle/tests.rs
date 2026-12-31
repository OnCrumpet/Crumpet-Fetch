use super::*;

fn folder(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crumpet-mac-update-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The app itself is left alone by a file that is not its maker's, whatever is in it.
#[test]
fn a_file_its_maker_did_not_sign_is_not_opened() {
    let dir = folder("signed");
    let path = dir.join("Harbor.app");
    std::fs::create_dir_all(path.join("Contents")).unwrap();
    let file = dir.join("new.zip");
    std::fs::write(&file, "PK\x03\x04 and more").unwrap();
    let text = |what: &str| what.to_string();
    let here = Installed {
        bundle: text("com.example.Harbor"),
        name: text("Harbor"),
        version: text("1"),
        build: text("1"),
        feed: text("https://harbor.example/feed.xml"),
        key: text("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="),
        path: path.clone(),
    };
    let why = take(&file, &here, "c2ln", "2").unwrap_err().told("Harbor");
    assert_eq!(why.summary, "The new version of Harbor is not signed by its maker, so it was not installed.");
    assert_eq!(names(&dir), ["Harbor.app", "new.zip"], "and nothing of it was unpacked");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The power went between the two moves: the app is given its name again. An old one that
/// is not needed any more goes, and never comes back as an app that was deleted since.
#[test]
fn an_app_that_was_cut_off_is_put_back() {
    let dir = folder("cut");
    for place in [
        "Mine.app/new",
        ".Mine.app.crumpet-old/old",
        ".Gone.app.crumpet-old/old",
        ".Half.app.crumpet-gone/old",
        "Maker 2.1/.In.app.crumpet-old/old",
        "Whole.app/.Not.app.crumpet-old/old",
        ".Other.crumpet-old",
    ] {
        std::fs::create_dir_all(dir.join(place)).unwrap();
    }
    put_back_what_was_cut_off(std::slice::from_ref(&dir));
    assert_eq!(names(&dir), [".Other.crumpet-old", "Gone.app", "Maker 2.1", "Mine.app", "Whole.app"]);
    assert!(dir.join("Mine.app/new").is_dir() && dir.join("Gone.app/old").is_dir());
    assert_eq!(names(&dir.join("Maker 2.1")), ["In.app"]);
    assert_eq!(names(&dir.join("Whole.app")), [".Not.app.crumpet-old"], "what is in an app is its own");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What a download is, is told by what is in it and not by its address.
#[test]
fn what_a_download_is_packed_as_is_told_from_the_file() {
    let dir = folder("kinds");
    let is = |bytes: &[u8]| {
        std::fs::write(dir.join("download"), bytes).unwrap();
        packed_as(&dir.join("download")).unwrap()
    };
    let mut disk = vec![0u8; 2000];
    disk[2000 - 512..2000 - 508].copy_from_slice(b"koly");
    assert_eq!(is(&disk), Some(Packed::Disk));
    assert_eq!(is(b"PK\x03\x04"), Some(Packed::Zip));
    for tar in [&b"\x1f\x8b\x08"[..], b"BZh9", b"\xfd7zXZ\0"] {
        assert_eq!(is(tar), Some(Packed::Tar));
    }
    for other in [&b"xar!"[..], b"", b"<html>"] {
        assert_eq!(is(other), None);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A small app that does nothing, at this version.
#[cfg(target_os = "macos")]
fn app(at: &Path, bundle: &str, build: &str) -> PathBuf {
    let path = at.join("Harbor.app");
    std::fs::create_dir_all(path.join("Contents/MacOS")).unwrap();
    let program = path.join("Contents/MacOS/Harbor");
    std::fs::copy("/bin/sleep", &program).unwrap();
    use std::os::unix::fs::PermissionsExt;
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

#[cfg(target_os = "macos")]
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
#[cfg(target_os = "macos")]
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
#[cfg(target_os = "macos")]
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
    assert_eq!(installed_at(&here.path).unwrap().build, "1");
    assert_eq!(names(&home), ["Harbor.app"], "nothing is left beside it");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[cfg(target_os = "macos")]
fn an_app_that_is_open_is_not_replaced() {
    // (A name with a letter that is not English, in a folder far down.)
    let top = folder("open");
    let dir = top.join("a folder with a rather long name, as people have them, in another").join("Müllers Programme");
    std::fs::create_dir_all(&dir).unwrap();
    let here = installed_at(&app(&dir, "com.example.Harbor", "1")).unwrap();
    can_be_replaced(&here).unwrap();
    let mut open = Command::new(here.path.join("Contents/MacOS/Harbor")).arg("60").spawn().unwrap();
    let said = can_be_replaced(&here);
    // Nor where it was opened while the new one was being fetched.
    let (new, zip) = (dir.join("new"), dir.join("download"));
    std::fs::create_dir_all(&new).unwrap();
    let newer = app(&new, "com.example.Harbor", "2");
    run("/usr/bin/ditto", &["-c", "-k", "--keepParent", newer.to_str().unwrap(), zip.to_str().unwrap()]);
    let late = put_in_place(&zip, &here, "2");
    open.kill().unwrap();
    open.wait().unwrap();
    assert_eq!(said.unwrap_err().told("Harbor").summary, "Close Harbor to update it.");
    assert_eq!(late.unwrap_err().told("Harbor").summary, "Close Harbor to update it.");
    assert_eq!(names(&dir), ["Harbor.app", "download", "new"]);
    assert_eq!(installed_at(&here.path).unwrap().build, "1");
    std::fs::remove_dir_all(&top).unwrap();
}

/// An app Apple signed: what is not Apple's is not taken for a newer version of it.
#[test]
#[cfg(target_os = "macos")]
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

/// The page may have been open for hours. What is put in is what was asked for there, and a
/// version its maker wants chosen only where that was said.
#[test]
fn only_the_version_that_was_asked_for_is_put_in() {
    struct Feed(&'static str, bool);
    impl Http for Feed {
        fn get(&self, _: &str) -> Result<String> {
            let asks =
                if self.1 { "<sparkle:minimumAutoupdateVersion>90</sparkle:minimumAutoupdateVersion>" } else { "" };
            Ok(format!(
                "<rss><item><sparkle:version>{}</sparkle:version>{asks}<enclosure url=\"https://harbor.example/{}.zip\" \
                 sparkle:edSignature=\"x\"/></item></rss>",
                self.0, self.0
            ))
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::Cancelled)
        }
    }
    let here = Installed {
        path: PathBuf::from("/Applications/Harbor.app"),
        bundle: "com.example.Harbor".into(),
        name: "Harbor".into(),
        version: "1.5".into(),
        build: "50".into(),
        feed: "https://harbor.example/feed.xml".into(),
        key: String::new(),
    };
    let mac = Mac::of(&Platform::preset("macos-arm64").unwrap());
    let put_in = |feed: Feed, url: &str, knowing: bool| {
        still_as_asked(offered(&feed, &here, mac).unwrap(), &Asked { url, knowing }).map(|offer| offer.map(|o| o.build))
    };
    let (sixty, seventy) = ("https://harbor.example/60.zip", "https://harbor.example/70.zip");
    assert_eq!(put_in(Feed("60", false), sixty, false).unwrap().as_deref(), Some("60"));
    assert!(put_in(Feed("70", false), sixty, false).is_err(), "another one is there since");
    assert!(put_in(Feed("70", true), seventy, false).is_err(), "nobody was told that it is to be chosen");
    assert_eq!(put_in(Feed("70", true), seventy, true).unwrap().as_deref(), Some("70"));
    assert_eq!(put_in(Feed("50", false), sixty, false).unwrap(), None, "it brought itself up to date");
    // The one that is newer now needs a newer Mac: that is not "you have the newest".
    struct Later;
    impl Http for Later {
        fn get(&self, _: &str) -> Result<String> {
            let later = "<sparkle:minimumSystemVersion>99.0</sparkle:minimumSystemVersion><enclosure";
            Ok(Feed("60", false).get("")?.replace("<enclosure", later))
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::Cancelled)
        }
    }
    let now = offered(&Later, &here, mac).unwrap();
    let why = still_as_asked(now, &Asked { url: sixty, knowing: false }).unwrap_err().told("Harbor");
    assert!(format!("{:?}", why.detail).contains("has changed since you looked"), "{:?}", why.detail);
}
