use super::*;
use crate::version::offers_newer;

/// 32 bytes, in Base64.
const KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

struct Feed(String);
impl Http for Feed {
    fn get(&self, url: &str) -> Result<String> {
        assert_eq!(url, "https://harbor.example/feed.xml?for=mac&of=1");
        Ok(self.0.clone())
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
}

fn plist(bundle: &str, version: &str, build: &str, feed: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<dict>\n\
        <key>CFBundleDocumentTypes</key><array><dict><key>CFBundleIdentifier</key><string>not.this</string></dict></array>\n\
        <key>LSRequiresNative</key><true/>\n\
        <key>CFBundleIdentifier</key>\n\t<string>{bundle}</string>\n\
        <key>CFBundleShortVersionString</key><string>{version}</string>\n\
        <key>CFBundleVersion</key><string>{build}</string>\n\
        <key>SUFeedURL</key><string>{feed}</string>\n\
        <key>SUPublicEDKey</key><string>{KEY}</string>\n</dict>\n</plist>\n"
    )
}

const FEED: &str = "https://harbor.example/feed.xml?for=mac&amp;of=1";

fn put(folder: &Path, app: &str, plist: &str) -> PathBuf {
    let path = folder.join(format!("{app}.app"));
    std::fs::create_dir_all(path.join("Contents")).unwrap();
    std::fs::write(path.join("Contents/Info.plist"), plist).unwrap();
    path
}

fn mac(test: &str, feed: &str) -> (Sparkle, PathBuf) {
    let dir = std::env::temp_dir().join(format!("crumpet-sparkle-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let platform = Platform::preset("macos-arm64").unwrap();
    (Sparkle::new(Arc::new(Feed(feed.to_string())), &platform).in_folders(vec![dir.clone()]), dir)
}

fn item(build: &str, version: &str, more: &str) -> String {
    format!(
        "<item><title>Harbor {version}</title><pubDate>Tue, 08 Dec 2026 15:42:33 +0000</pubDate>\
        <sparkle:version>{build}</sparkle:version><sparkle:shortVersionString>{version}</sparkle:shortVersionString>\
        <description><![CDATA[<p>Maps &amp; more</p>]]></description>{more}\
        <enclosure url=\"https://harbor.example/Harbor-{build}.zip?a=1&amp;b=2\" length=\"77\" type=\"application/octet-stream\" sparkle:edSignature=\"c2ln\" />\
        </item>"
    )
}

fn feed(items: &[String]) -> String {
    format!("<rss><channel><title>Harbor</title>{}</channel></rss>", items.join("\n"))
}

#[test]
fn an_app_that_says_where_its_updates_are_is_looked_after() {
    let (sparkle, dir) = mac("installed", "");
    let harbor = put(&dir, "Harbor", &plist("com.example.Harbor", "1.5", "150", FEED));
    // One its maker keeps in a folder with others.
    put(&dir.join("Example"), "Quay", &plist("com.example.Quay", "2.0", "9", FEED));
    // With no feed; one over a line anybody can change; with no key; the App Store's own;
    // and one inside another app.
    put(&dir, "Plain", &plist("com.example.Plain", "1", "1", ""));
    put(&dir, "Open", &plist("com.example.Open", "1", "1", "http://harbor.example/feed.xml"));
    put(&dir, "NoKey", &plist("com.example.NoKey", "1", "1", FEED).replace(KEY, "short"));
    let store = put(&dir, "Store", &plist("com.example.Store", "1", "1", FEED));
    std::fs::create_dir_all(store.join("Contents/_MASReceipt")).unwrap();
    put(&harbor.join("Contents/Helpers"), "Inner", &plist("com.example.Inner", "1", "1", FEED));

    let mut found: Vec<String> =
        sparkle.installed_apps().into_iter().map(|app| format!("{} {}", app.key, app.name)).collect();
    found.sort();
    assert_eq!(found, ["com.example.Harbor Harbor", "com.example.Quay Quay"]);
    assert_eq!(sparkle.on_device("com.example.Harbor"), Some(("1.5".into(), Some(harbor.clone()))));
    assert!(sparkle.on_device("not.this").is_none(), "said further in, of something else");
    let summary = sparkle.summary("com.example.Harbor").unwrap();
    assert_eq!((summary.name.as_str(), summary.homepage.as_str()), ("Harbor", "https://harbor.example/"));

    // It is gone, and is known to be.
    std::fs::remove_dir_all(&harbor).unwrap();
    assert!(sparkle.on_device("com.example.Harbor").is_none());
}

#[test]
fn the_newest_version_for_this_mac_is_offered() {
    let only = |needs: &str| format!("<sparkle:{needs}");
    let items = [
        item("160", "1.6", ""),
        item("150", "1.5", ""),
        item("210", "2.1", &only("channel>beta</sparkle:channel>")),
        item("220", "2.2", &only("minimumSystemVersion>99.0</sparkle:minimumSystemVersion>")),
        item("230", "2.3", &only("maximumSystemVersion>11.0</sparkle:maximumSystemVersion>")),
        item("240", "2.4", &only("minimumUpdateVersion>200</sparkle:minimumUpdateVersion>")),
        item("250", "2.5", &only("informationalUpdate></sparkle:informationalUpdate>")),
        item("260", "2.6", "").replace("sparkle:edSignature", "sparkle:dsaSignature"),
        item("270", "2.7", "").replace("https://", "http://"),
        format!("<!-- {} -->", item("280", "2.8", "")),
        // An installer for the whole Mac; a file for another system.
        item("290", "2.9", "").replace(".zip?", ".pkg?"),
        item("300", "3.0", "").replace("<enclosure", "<enclosure sparkle:installationType=\"package\""),
        item("310", "3.1", "").replace("<enclosure", "<enclosure sparkle:os=\"windows\""),
        // (The one that is offered has the changes from the version before beside it.)
        item(
            "170",
            "1.7",
            "<sparkle:deltas><enclosure url=\"https://harbor.example/d\" sparkle:edSignature=\"x\"/></sparkle:deltas>",
        ),
    ];
    let (sparkle, dir) = mac("offer", &feed(&items));
    put(&dir, "Harbor", &plist("com.example.Harbor", "1.5", "150", FEED));
    let release = sparkle.releases("com.example.Harbor").unwrap().remove(0);
    assert_eq!((release.version.as_str(), release.published.as_str()), ("1.7", "2026-12-08"));
    assert!(release.notes.contains("Maps & more") && !release.notes.contains('<'), "{}", release.notes);
    let asset = &release.assets[0];
    assert_eq!((asset.url.as_str(), asset.size), ("https://harbor.example/Harbor-170.zip?a=1&b=2", 77));
    assert_eq!(sparkle.versions(&["com.example.Harbor".into()]), [("com.example.Harbor".into(), "1.7".into())]);
    let here = Platform::preset("macos-arm64").unwrap();
    let plan = crate::plan::plan(asset, asset.info.as_ref().unwrap(), &here);
    assert_eq!((plan.action, plan.verb.as_str()), (crate::plan::Action::UpdateMacApp, "Update"));
}

/// A step up that the maker has people choose (it may need a new licence) is offered, and
/// never made with nobody there.
#[test]
fn a_version_its_maker_asks_about_is_the_persons_to_choose() {
    let asks = "<sparkle:minimumAutoupdateVersion>300</sparkle:minimumAutoupdateVersion>";
    for (build, action) in [("280", crate::plan::Action::UpgradeMacApp), ("300", crate::plan::Action::UpdateMacApp)] {
        let (sparkle, dir) = mac("asks", &feed(&[item("310", "3.1", asks)]));
        put(&dir, "Harbor", &plist("com.example.Harbor", "2.8", build, FEED));
        let asset = sparkle.releases("com.example.Harbor").unwrap().remove(0).assets.remove(0);
        let here = Platform::preset("macos-arm64").unwrap();
        assert_eq!(crate::plan::plan(&asset, asset.info.as_ref().unwrap(), &here).action, action);
    }
}

#[test]
fn a_version_for_apples_own_processors_is_not_for_an_intel_mac() {
    let needs = "<sparkle:hardwareRequirements>arm64</sparkle:hardwareRequirements>";
    let text = feed(&[item("170", "1.7", needs), item("160", "1.6", "")]);
    let (sparkle, dir) = mac("arm", &text);
    let path = put(&dir, "Harbor", &plist("com.example.Harbor", "1.5", "150", FEED));
    let here = installed_at(&path).unwrap();
    let version = |now: Newer| match now {
        Newer::Offered(offer) => offer.version,
        other => format!("{other:?}"),
    };
    assert_eq!(version(sparkle.offer(&here).unwrap()), "1.7");
    let intel = Mac { arch: Arch::X86_64, ..sparkle.mac };
    assert_eq!(version(offered(&Feed(text), &here, intel).unwrap()), "1.6");
}

/// "You have the newest version" is said of no app that has a newer one it cannot be given
/// here, nor where its maker's list cannot be read.
#[test]
fn a_newer_version_that_is_not_for_this_mac_is_not_kept_quiet() {
    let needs = |what: &str| format!("<sparkle:{what}");
    let not_here = [
        item("200", "2.0", &needs("minimumSystemVersion>99.0</sparkle:minimumSystemVersion>")),
        item("200", "2.0", &needs("minimumUpdateVersion>190</sparkle:minimumUpdateVersion>")),
        item("200", "2.0", "").replace("sparkle:edSignature", "sparkle:dsaSignature"),
        item("200", "2.0", "").replace(".zip?", ".pkg?"),
    ];
    for newer in not_here {
        let (sparkle, dir) = mac("not-here", &feed(&[newer.clone(), item("150", "1.5", "")]));
        put(&dir, "Harbor", &plist("com.example.Harbor", "1.5", "150", FEED));
        let releases = sparkle.releases("com.example.Harbor").unwrap();
        assert_eq!(releases.len(), 1, "{newer}");
        assert!(releases[0].version == "2.0" && releases[0].assets.is_empty(), "{newer}");
    }
    // Tests for those who asked for them, and what is only to be read, are no news.
    let quiet = [
        item("200", "2.0", &needs("channel>beta</sparkle:channel>")),
        item("200", "2.0", &needs("informationalUpdate></sparkle:informationalUpdate>")),
        item("150", "1.5", ""),
    ];
    let (sparkle, dir) = mac("quiet", &feed(&quiet));
    put(&dir, "Harbor", &plist("com.example.Harbor", "1.5", "150", FEED));
    assert!(sparkle.releases("com.example.Harbor").unwrap().is_empty());
    for page in ["<html><body>Back soon</body></html>", "", &feed(&[])] {
        let (sparkle, dir) = mac("unread", page);
        put(&dir, "Harbor", &plist("com.example.Harbor", "1.5", "150", FEED));
        let said = sparkle.releases("com.example.Harbor").unwrap_err().to_string();
        assert!(said.contains("could not be read"), "{page}: {said}");
    }
}

/// What counts is the maker's own number. The one people read may stay as it was, and is
/// then written with the other, so that it is seen to be an update.
#[test]
fn which_is_newer_goes_by_the_makers_count() {
    let (sparkle, dir) = mac("count", &feed(&[item("151", "1.5", "")]));
    let key = "com.example.Harbor".to_string();
    let newest = |sparkle: &Sparkle| sparkle.versions(std::slice::from_ref(&key)).remove(0).1;
    put(&dir, "Harbor", &plist(&key, "1.5", "150", FEED));
    assert_eq!(newest(&sparkle), "1.5-151");
    assert!(offers_newer(SourceKind::Sparkle, "1.5-151", "1.5"));
    // Once it is there, there is nothing newer; nor for one that is ahead of its feed.
    for build in ["151", "152"] {
        let (sparkle, dir) = mac("count", &feed(&[item("151", "1.5", "")]));
        put(&dir, "Harbor", &plist(&key, "1.5", build, FEED));
        assert_eq!(newest(&sparkle), "1.5", "{build}");
        assert!(sparkle.releases(&key).unwrap().is_empty() && !offers_newer(SourceKind::Sparkle, "1.5", "1.5"));
    }
}

#[test]
#[cfg(feature = "net")]
fn a_file_is_its_makers_only_by_its_signature() {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    let secret = Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();
    let pair = Ed25519KeyPair::from_pkcs8(secret.as_ref()).unwrap();
    let key = crate::b64::encode(pair.public_key().as_ref());
    let signature = crate::b64::encode(pair.sign(b"the new version").as_ref());
    assert!(is_the_makers(&key, b"the new version", &signature));
    assert!(!is_the_makers(&key, b"the new version, changed", &signature));
    assert!(!is_the_makers(KEY, b"the new version", &signature));
    assert!(!is_the_makers(&key, b"the new version", ""));
}
