use super::*;
use crate::catalog::Catalog;
use crate::demo::DemoHttp;
use crate::index::Index;
use std::sync::Mutex;

/// Answers by what an address holds, the first that fits; a 404 for the rest. What it was
/// asked is written down.
#[derive(Default)]
struct Web {
    answers: Vec<(&'static str, String)>,
    /// What a download brings, and the sum it is said to have.
    file: Vec<u8>,
    asked: Mutex<Vec<String>>,
}

impl Web {
    fn with(answers: &[(&'static str, &str)]) -> Arc<Web> {
        let answers = answers.iter().map(|(part, body)| (*part, body.to_string())).collect();
        Arc::new(Web { answers, ..Web::default() })
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

fn sum_of(bytes: &[u8]) -> String {
    use sha2::Digest;
    crate::http::hex(&sha2::Sha256::digest(bytes))
}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        match self.answers.iter().find(|(part, _)| url.contains(part)) {
            Some((_, body)) if body == "offline" => Err(Error::Network("no route".into())),
            Some((_, body)) => Ok(body.clone()),
            None => Err(Error::NotFound(url.to_string())),
        }
    }

    fn download(&self, url: &str, to: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        std::fs::write(to, &self.file)?;
        Ok(sum_of(&self.file))
    }
}

/// As Open VSX answered on 2026-12-29, cut down.
const PYTHON: &str = r#"{"extensions":[
    {"averageRating":3.875,"deprecated":false,"description":"Python language support","displayName":"Python",
     "downloadCount":68645834,"files":{"icon":"https://open-vsx.org/api/ms-python/python/2026.14.0/file/icon.png"},
     "name":"python","namespace":"ms-python","timestamp":"2026-12-10T03:46:40.460040Z","verified":true,"version":"2026.14.0"},
    {"deprecated":true,"displayName":"Python Old","name":"old","namespace":"ann","version":"1.0.0"},
    {"deprecated":false,"displayName":"Jupyter","description":"For Python notebooks","name":"jupyter","namespace":"ms-toolsai","version":"1.0.0"},
    {"deprecated":false,"displayName":"Python Odd","name":"--force","namespace":"ann","version":"1.0.0"},
    {"name":3}],"offset":0,"totalSize":5}"#;

/// Red Hat's Java, of the same day: a file for each system, and one for the rest.
const JAVA: &str = r#"{"deprecated":false,"description":"Java Linting and more","displayName":"Language Support for Java(TM) by Red Hat",
    "downloadCount":49998313,"downloadSizes":{"linux-x64":138260659,"universal":53567653},
    "downloads":{"linux-x64":"https://open-vsx.org/api/redhat/java/linux-x64/1.60.2026122508/file/redhat.java-1.60.2026122508@linux-x64.vsix",
                 "universal":"https://open-vsx.org/api/redhat/java/1.60.2026122508/file/redhat.java-1.60.2026122508.vsix"},
    "files":{"readme":"https://open-vsx.org/api/redhat/java/1.60.2026122508/file/readme.md"},
    "license":"%java.license%","name":"java","namespace":"redhat","preRelease":true,
    "repository":"https://github.com/redhat-developer/vscode-java.git","timestamp":"2026-12-25T08:14:27.751265Z",
    "verified":true,"version":"1.60.2026122508"}"#;

const SUM: &str = "70861685ddd9029b24a7da50c0158a908bc1bbd169b69faa3104a8473f1cf6fc";

/// Blender's list of the same day, cut down: one for all systems, one for each of two, a
/// theme, an asset library, and one with an end.
const BLENDER: &str = r#"{"version":"v1","blocklist":[],"data":[
    {"id":"direct_dim","name":"DirectDim","version":"1.3.0","tagline":"Rhino-style dimensions","archive_size":61966,
     "archive_hash":"sha256:79e4da2e91479842f604d39998bdcc0b267869594f82840389029fc938d4e6ef",
     "archive_url":"https://extensions.blender.org/download/sha256:79e4/add-on-direct-dim-v1.3.0.zip","type":"add-on",
     "blender_version_min":"4.2.0","website":"https://extensions.blender.org/add-ons/direct-dim/","maintainer":"Ann",
     "license":["SPDX:GPL-3.0-or-later"]},
    {"id":"FDMfier","name":"FDMfier","version":"1.2.0","tagline":"FDM print previews","archive_size":319958,
     "archive_hash":"sha256:e1d51aae169e1e5d4d471a89fdc5529432a442e429bb118743b9f7f41910f3f2",
     "archive_url":"https://extensions.blender.org/download/sha256:e1d5/add-on-fdmfier-v1.2.0-macos-arm64.zip","type":"add-on",
     "blender_version_min":"5.2.0","website":"https://extensions.blender.org/add-ons/fdmfier/","platforms":["macos-arm64"]},
    {"id":"FDMfier","name":"FDMfier","version":"1.2.0","tagline":"FDM print previews","archive_size":1996256,
     "archive_hash":"sha256:70861685ddd9029b24a7da50c0158a908bc1bbd169b69faa3104a8473f1cf6fc",
     "archive_url":"https://extensions.blender.org/download/sha256:7086/add-on-fdmfier-v1.2.0-linux-x64.zip","type":"add-on",
     "blender_version_min":"5.2.0","blender_version_max":"5.4.0","website":"https://extensions.blender.org/add-ons/fdmfier/","platforms":["linux-x64"]},
    {"id":"limitless","name":"Limitless","version":"1.0.1","tagline":"A theme","archive_size":5268,
     "archive_hash":"sha256:1d558f56d34221c192f437844ddf6e8d9e306e061d0fac79a90995ff2ae22499",
     "archive_url":"https://elsewhere.example/theme-limitless-v1.0.1.zip","type":"theme",
     "blender_version_min":"4.2.0","website":"https://extensions.blender.org/themes/limitless/"},
    {"id":"scans","name":"Scans","version":"1.1.0","archive_size":464,
     "archive_hash":"sha256:d44c11f50661d0812b740bdcd70f6e451cc85a98181174f3f0569443e2e5b2cf",
     "archive_url":"https://extensions.blender.org/download/x.zip","type":"asset-library",
     "blender_version_min":"5.3.0","website":"https://extensions.blender.org/asset-libraries/scans/"}]}"#;

/// Dash to Dock at GNOME's site, of the same day, with fewer versions.
const DOCK: &str = r#"{"uuid":"dash-to-dock@micxgx.gmail.com","name":"Dash to Dock","creator":"michele_g","pk":307,
    "description":"A dock for the Gnome Shell.\nIt moves the dash.","icon":"/extension-data/icons/icon_307_2.png",
    "screenshot":"/extension-data/screenshots/screenshot_307_90H8hVD.jpg","downloads":12761698,
    "url":"https://ubuntu.github.io/dash-to-dock/","link":"/extension/307/dash-to-dock/",
    "shell_version_map":{"3.38":{"pk":19642,"version":69},"44":{"pk":42426,"version":84},"48":{"pk":79422,"version":111}}}"#;

/// Three of Kodi's list of the same day, cut down, one marked as broken, and a library.
const KODI: &str = r#"<?xml version='1.0' encoding='utf-8'?>
<addons><addon id="script.trakt" name="Trakt" version="3.9.0" provider-name="Trakt.tv, Razzeee"><requires><import addon="xbmc.python" version="3.0.0" /></requires><extension point="xbmc.python.script" library="defaultscript.py"><provides>executable</provides></extension><extension point="xbmc.service" library="default.py" /><extension point="xbmc.addon.metadata" name="trakt.metadata"><platform>all</platform><license> GPL-2.0-only</license><website>https://trakt.tv</website><assets><icon>icon.png</icon><screenshot>resources/image-01.png</screenshot><screenshot>../../elsewhere.png</screenshot></assets><summary lang="de_DE">Auf Deutsch</summary><summary lang="en_GB">TV &amp; movie scrobbler for Trakt.tv</summary><description lang="en_GB">Scrobble everything![CR][CR][B]Free[/B] at [the site]</description><size>1093649</size></extension></addon>
<addon id="pvr.demo" name="PVR Demo" version="21.1.0" provider-name="Team Kodi"><extension point="kodi.pvrclient" library_windx="x.dll"/><extension point="xbmc.addon.metadata"><platform>windows-x86_64</platform><summary lang="en_GB">Demo</summary></extension></addon>
<addon id="plugin.video.gone" name="Gone" version="1.0.0" provider-name="x"><extension point="xbmc.python.pluginsource" library="a.py"/><extension point="xbmc.addon.metadata"><platform>all</platform><lifecyclestate type="broken">gone</lifecyclestate></extension></addon>
<addon id="script.module.requests" name="requests" version="2.31.0" provider-name="x"><extension point="xbmc.python.module" library="lib"/><extension point="xbmc.addon.metadata"><platform>all</platform></extension></addon></addons>"#;

fn place(name: &str) -> std::path::PathBuf {
    let place = std::env::temp_dir().join(format!("crumpet-extensions-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(&place).unwrap();
    place
}

/// A device with none of the apps on it, and with this version of GNOME Shell.
fn source(http: Arc<Web>, name: &str, platform: &str, shell: Option<&str>) -> Extensions {
    let home = place(name);
    let dirs = Dirs {
        cache: home.join("cache"),
        programs: vec![home.join("bin")],
        flatpak_roots: Vec::new(),
        ..Dirs::for_current_user()
    };
    let source = Extensions::new(http, &Platform::preset(platform).unwrap(), &dirs);
    source.shell.set(shell.map(str::to_string)).unwrap();
    source
}

const LINUX: &str = "linux-x64-debian";

fn id(id: &str) -> AppId {
    AppId::parse(id).unwrap()
}

fn names(found: &[AppSummary]) -> Vec<&str> {
    found.iter().map(|app| app.name.as_str()).collect()
}

/// Somebody with none of these apps searches for an app: no site hears of it.
#[test]
fn a_search_asks_a_site_only_where_its_app_is_named_or_here() {
    let web = Web::with(&[("open-vsx.org", PYTHON), ("extension-query", &format!(r#"{{"extensions":[{DOCK}]}}"#))]);
    let nothing = source(web.clone(), "none-here", LINUX, None);
    for typed in ["python", "vscodium", "gnome calculator", "blender", "dash to dock", "py"] {
        assert_eq!(nothing.search(typed, 10).unwrap(), Vec::new(), "{typed}");
        assert_eq!(web.asked(), Vec::<String>::new(), "{typed}");
    }
    // Named: that site alone.
    let found = nothing.search("vscodium python", 10).unwrap();
    // (Not Jupyter, which only speaks of it; not what is no longer looked after; not one
    // whose name would be read as an option.)
    assert_eq!(names(&found), ["Python"]);
    assert_eq!(web.asked(), ["https://open-vsx.org/api/-/search?query=python&size=20&sortBy=relevance"]);
    assert_eq!(found[0].adds_to.as_ref().unwrap().id, id("flathub:com.vscodium.codium"));
    assert_eq!((found[0].version.as_deref(), found[0].downloads), (Some("2026.14.0"), Some(68645834)));
    // In GNOME: its site alone, for the version that is here.
    let gnome = source(web.clone(), "in-gnome", LINUX, Some("48"));
    assert_eq!(names(&gnome.search("dash to dock", 10).unwrap()), ["Dash to Dock"]);
    let asked = web.asked();
    assert!(asked.len() == 1 && asked[0].contains("extensions.gnome.org") && asked[0].contains("shell_version=48"));
}

#[cfg(unix)]
#[test]
fn an_editor_that_is_here_has_its_site_asked_and_is_what_the_add_on_is_for() {
    let web = Web::with(&[("open-vsx.org", PYTHON)]);
    let home = place("code-oss");
    std::fs::write(home.join("code-oss"), "").unwrap();
    let dirs = Dirs { programs: vec![home], flatpak_roots: Vec::new(), ..Dirs::for_current_user() };
    let source = Extensions::new(web, &Platform::preset("linux-x64-arch").unwrap(), &dirs);
    source.shell.set(None).unwrap();
    let found = source.search("python", 10).unwrap();
    assert_eq!(found[0].adds_to.as_ref().unwrap().id, id("pacman:code"));
}

#[test]
fn an_editor_gets_the_file_for_its_system_with_its_checksum() {
    let web = Web::with(&[(".sha256", SUM), ("readme.md", "# Java"), ("/api/redhat/java", JAVA)]);
    let of =
        |name, platform| source(web.clone(), name, platform, None).extension("open-vsx/redhat/java", None).unwrap();
    let own = of("java-own", LINUX);
    assert_eq!((own.word.as_str(), own.version.as_str()), ("redhat.java", "1.60.2026122508"));
    let file = own.file.unwrap();
    assert_eq!((file.name.as_str(), file.size), ("redhat.java-1.60.2026122508@linux-x64.vsix", Some(138260659)));
    assert_eq!(file.sha256, SUM);
    assert!(web.asked().iter().any(|url| url.ends_with("@linux-x64.sha256")));
    // None for this system: the one for all of them.
    let rest = of("java-rest", "windows-arm64").file.unwrap();
    assert_eq!((rest.name.as_str(), rest.size), ("redhat.java-1.60.2026122508.vsix", Some(53567653)));
    let there = source(web, "java-page", LINUX, None);
    let page = there.summary("open-vsx/redhat/java").unwrap();
    assert_eq!((page.license, page.verified), (None, true));
    assert_eq!(page.links, [("source", "https://github.com/redhat-developer/vscode-java".to_string())]);
    assert_eq!(there.about("open-vsx/redhat/java").unwrap().as_deref(), Some("# Java"));
    assert!(there.releases("open-vsx/redhat/java").unwrap()[0].prerelease);
}

/// A file from elsewhere, or with nothing to check it by, is not offered.
#[test]
fn a_file_is_taken_only_from_the_site_itself_and_with_a_checksum() {
    let elsewhere = JAVA.replace("https://open-vsx.org/api/redhat/java/", "https://open-vsx.org.example/api/");
    let web = Web::with(&[(".sha256", SUM), ("/api/redhat/java", &elsewhere)]);
    assert!(source(web, "elsewhere", LINUX, None).extension("open-vsx/redhat/java", None).is_err());
    let web = Web::with(&[(".sha256", "<html>Not found</html>"), ("/api/redhat/java", JAVA)]);
    assert!(source(web, "no-sum", LINUX, None).extension("open-vsx/redhat/java", None).is_err());
    let web = Web::with(&[("/api/v1/extensions/", BLENDER)]);
    let blender = source(web, "theme-elsewhere", LINUX, None);
    assert!(blender.extension("blender/themes/limitless", None).is_err());
}

#[test]
fn blender_is_given_the_file_for_this_system_and_which_blenders_it_is_for() {
    let web = Web::with(&[("/api/v1/extensions/", BLENDER)]);
    let blender = id("flathub:org.blender.Blender");
    let linux = source(web.clone(), "blender", LINUX, None);
    let listed = linux.community_add_ons(&blender, 48).unwrap().apps;
    assert_eq!(names(&listed), ["DirectDim", "FDMfier"]);
    assert!(listed.iter().all(|app| app.adds_to.as_ref().unwrap().id == blender));
    let one = linux.extension("blender/add-ons/fdmfier", None).unwrap();
    assert_eq!((one.word.as_str(), one.file.unwrap().sha256.as_str()), ("FDMfier", SUM));
    assert_eq!((one.app_from.as_deref(), one.app_before.as_deref()), (Some("5.2.0"), Some("5.4.0")));
    // Nothing for Windows is made of the files for the two others.
    let windows = source(web, "blender-windows", "windows-x64", None);
    assert_eq!(names(&windows.community_add_ons(&blender, 48).unwrap().apps), ["DirectDim"]);
    assert!(windows.extension("blender/add-ons/fdmfier", None).is_err());
    // What Blender takes back is gone here too.
    let less = BLENDER.replace(r#""blocklist":[]"#, r#""blocklist":[{"id":"direct_dim","reason":"harmful"}]"#);
    let less = source(Web::with(&[("/api/v1/extensions/", &less)]), "blender-blocked", LINUX, None);
    assert_eq!(names(&less.community_add_ons(&blender, 48).unwrap().apps), ["FDMfier"]);
}

#[test]
fn an_extension_for_gnome_has_the_version_for_the_shell_that_is_here() {
    let web = Web::with(&[("extension-info", DOCK)]);
    let key = "gnome/307/dash-to-dock@micxgx.gmail.com";
    let at = |name, shell| source(web.clone(), name, LINUX, shell);
    let one = at("shell-44", Some("44")).extension(key, None).unwrap();
    assert_eq!((one.version.as_str(), one.file), ("84", None));
    assert!(at("shell-51", Some("51")).extension(key, None).is_err(), "none for that version of the shell");
    assert_eq!(at("shell-none", None).releases(key).unwrap(), Vec::new());
    let there = at("shell-48", Some("48"));
    assert_eq!(there.summary(key).unwrap().summary, "A dock for the Gnome Shell.");
    assert_eq!(
        there.pictures(key),
        ["https://extensions.gnome.org/extension-data/screenshots/screenshot_307_90H8hVD.jpg"]
    );
    // The number in the id is another extension's: not taken for that one.
    assert!(there.summary("gnome/308/dash-to-dock@micxgx.gmail.com").is_err());
    for (said, version) in [
        ("GNOME Shell 48.2", Some("48")),
        ("GNOME Shell 47.beta", Some("47")),
        ("GNOME Shell 3.38.4", Some("3.38")),
        ("", None),
    ] {
        assert_eq!(gnome::version_of(said).as_deref(), version);
    }
}

#[test]
fn kodis_list_shows_what_a_person_uses_in_plain_words() {
    let device = Platform::preset(LINUX).unwrap();
    let all = kodi::read(KODI, &device);
    assert_eq!(all.iter().map(|one| one.word.as_str()).collect::<Vec<_>>(), ["script.trakt"]);
    let trakt = &all[0];
    assert_eq!(trakt.app.summary, "TV & movie scrobbler for Trakt.tv");
    assert_eq!(trakt.about.as_deref(), Some("Scrobble everything!\n\nFree at [the site]"));
    assert_eq!(trakt.pictures, ["https://mirrors.kodi.tv/addons/omega/script.trakt/resources/image-01.png"]);
    assert_eq!((trakt.version.as_deref(), trakt.size), (Some("3.9.0"), Some(1093649)));
    let windows = kodi::read(KODI, &Platform::preset("windows-x64").unwrap());
    assert_eq!(windows.iter().map(|one| one.word.as_str()).collect::<Vec<_>>(), ["script.trakt", "pvr.demo"]);
}

/// The list comes from a mirror that others run: it is what Kodi's own server says it is,
/// or it is not read. It is not fetched twice in a day.
#[test]
fn kodis_list_is_checked_and_kept_for_a_day() {
    let sum = sum_of(KODI.as_bytes());
    let web = |said: &str| {
        let answers = vec![("addons.xml.gz?sha256", format!("{said}  addons.xml.gz"))];
        Arc::new(Web { answers, file: KODI.into(), ..Web::default() })
    };
    let kodi = id("flathub:tv.kodi.Kodi");
    let wrong = source(web(SUM), "kodi-wrong", LINUX, None);
    assert!(matches!(wrong.community_add_ons(&kodi, 48), Err(Error::DigestMismatch { .. })));
    let right = web(&sum);
    let there = source(right.clone(), "kodi-right", LINUX, None);
    assert_eq!(names(&there.community_add_ons(&kodi, 48).unwrap().apps), ["Trakt"]);
    assert_eq!(right.asked().len(), 2);
    assert_eq!(names(&there.search("trakt for kodi", 10).unwrap()), ["Trakt"]);
    assert_eq!(there.extension("kodi/official/script.trakt", None).unwrap().file, None);
    assert_eq!(right.asked(), Vec::<String>::new());
}

/// The app comes first, from its own store, and what is for it under it; its page lists
/// them; and an add-on's page offers it.
#[test]
fn a_search_and_an_apps_page_show_its_add_ons() {
    struct Flathub(Arc<Mutex<usize>>);
    impl Source for Flathub {
        fn kind(&self) -> SourceKind {
            SourceKind::Flathub
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(Vec::new())
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Flatpak")
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            *self.0.lock().unwrap() += 1;
            Ok(AppSummary::new(AppId::new(SourceKind::Flathub, key), "VSCodium"))
        }
        fn releases(&self, _: &str) -> Result<Vec<Release>> {
            Ok(Vec::new())
        }
    }
    let web = Web::with(&[(".sha256", SUM), ("/api/redhat/java", JAVA), ("/-/search", PYTHON)]);
    let asked = Arc::new(Mutex::new(0));
    let platform = Platform::preset(LINUX).unwrap();
    let sources: Vec<Arc<dyn Source>> =
        vec![Arc::new(Flathub(asked.clone())), Arc::new(source(web, "catalog", LINUX, None))];
    let mut catalog = Catalog::with_sources(platform, Arc::new(DemoHttp), sources, Index::default());
    let found = |catalog: &Catalog, typed: &str| -> Vec<String> {
        catalog.search(typed).apps.into_iter().map(|app| app.name).collect()
    };
    assert_eq!(found(&catalog, "vscodium python"), ["VSCodium", "Python"]);
    assert_eq!(*asked.lock().unwrap(), 1);
    // Nothing of its is found: nobody is asked for the app either.
    assert_eq!(found(&catalog, "python"), Vec::<String>::new());
    assert_eq!(*asked.lock().unwrap(), 1);
    let codium = id("flathub:com.vscodium.codium");
    assert_eq!(names(&catalog.community_add_ons(&codium).apps), ["Python", "Jupyter"]);
    assert!(catalog.community_add_ons(&id("flathub:org.gimp.GIMP")).apps.is_empty());
    let java = id("ext:open-vsx/redhat/java");
    let page = catalog.details(&java).unwrap();
    let offered = page.release.unwrap().options.remove(0);
    assert_eq!((offered.label().as_str(), offered.plan.action), ("App add-on", crate::plan::Action::Extension));
    assert_eq!(catalog.add_on_to(&java).map(|app| app.id), Some(codium.clone()));
    assert!(catalog.extension(&java, None, false).is_ok());
    catalog.set_parental(crate::parental::Policy { family_mode: true, adult_on_home: false, up_to_age: Some(12) });
    assert!(catalog.community_add_ons(&codium).apps.is_empty(), "nobody says for whom they are");
    assert!(catalog.extension(&java, None, false).is_err() && catalog.extension(&java, None, true).is_ok());
}

/// By the site's own count, and not by what was left out of its answer here.
#[test]
fn a_site_says_whether_that_is_all_it_has() {
    let list = |answers: &[(&'static str, &str)], app: &str, limit: usize| {
        let source = source(Web::with(answers), "all-it-has", LINUX, Some("48"));
        let all = source.community_add_ons(&id(app), limit).unwrap();
        (all.apps.len(), all.whole, all.more)
    };
    let codium = "flathub:com.vscodium.codium";
    // (Five were answered, of which two can be shown.)
    assert_eq!(list(&[("/-/search", PYTHON)], codium, 5), (2, true, false));
    let of_many = PYTHON.replace(r#""totalSize":5"#, r#""totalSize":9000"#);
    assert_eq!(list(&[("/-/search", &of_many)], codium, 5), (2, true, true));
    let blender = "flathub:org.blender.Blender";
    let answers = [("/api/v1/extensions/", BLENDER)];
    assert_eq!((list(&answers, blender, 2), list(&answers, blender, 1)), ((2, true, false), (1, true, true)));
    // A page of GNOME's is full with 25. One of these is odd, and is counted all the same.
    let page = |from: usize, count: usize| {
        let one = |at: usize| match at {
            7 => serde_json::json!({ "pk": "seven" }),
            _ => serde_json::json!({ "uuid": format!("a{at}@x.org"), "name": "A", "pk": at }),
        };
        serde_json::json!({ "extensions": (from..from + count).map(one).collect::<Vec<_>>() }).to_string()
    };
    let (first, second, short) = (page(1, 25), page(26, 25), page(26, 3));
    let gnome = |answers: &[(&'static str, &str)]| list(answers, "pacman:gnome-shell", 48);
    let first = ("&page=1&", first.as_str());
    assert_eq!(gnome(&[first, ("&page=2&", &second)]), (48, true, true));
    assert_eq!(gnome(&[first, ("&page=2&", &short)]), (27, true, false));
    assert_eq!(gnome(&[first]), (24, true, false), "the page after the last is not there");
    assert!(!gnome(&[first, ("&page=2&", "offline")]).1);
}

/// The whole of what the sites answered, where somebody has put it into this folder.
#[test]
#[ignore = "needs CRUMPET_REAL_ANSWERS, a folder with the answers named below"]
fn the_real_lists_are_read() {
    let folder = std::path::PathBuf::from(std::env::var_os("CRUMPET_REAL_ANSWERS").unwrap());
    let list = std::fs::read_to_string(folder.join("bl.json")).unwrap();
    let kodi = crate::appstream::read_maybe_gz(&folder.join("k-omega.gz")).unwrap();
    for platform in [LINUX, "windows-x64", "macos-arm64"] {
        let device = Platform::preset(platform).unwrap();
        let blender = blender::list(Web::with(&[("/extensions/", &list)]).as_ref(), &device).unwrap();
        let began = std::time::Instant::now();
        let kodi = kodi::read(&kodi, &device);
        println!("{platform}: {} for Blender, {} for Kodi in {:?}", blender.len(), kodi.len(), began.elapsed());
        for one in blender.iter().chain(&kodi).step_by(211) {
            println!("  {} {:?} {:?} {:?}", one.app.id, one.app.name, one.version, one.app.summary);
        }
        assert!(blender.len() > 1000 && kodi.len() > 300);
    }
    // One answer each of the two sites that are asked for a few at a time.
    let answer = |file: &str| std::fs::read_to_string(folder.join(file)).unwrap();
    let web = Web::with(&[
        ("/-/search", &answer("ovsx-search.json")),
        ("/api/redhat/java", &answer("ovsx-java.json")),
        ("/extension-query/", &answer("g-q.json")),
        ("/extension-info/", &answer("g-i.json")),
    ]);
    let editors = openvsx::most_used(web.as_ref(), 20).unwrap().all;
    let java = Key::read("open-vsx/redhat/java").unwrap();
    let java = openvsx::one(web.as_ref(), &java, None, &Platform::preset(LINUX).unwrap()).unwrap();
    let shell = gnome::search(web.as_ref(), "dash", Some("48")).unwrap();
    let dock = Key::read("gnome/307/dash-to-dock@micxgx.gmail.com").unwrap();
    let dock = gnome::one(web.as_ref(), &dock, Some("48")).unwrap();
    println!("{} at Open VSX, {} at GNOME's site", editors.len(), shell.len());
    for one in editors.iter().chain([&java]).chain(&shell).chain([&dock]) {
        println!("  {} {:?} {:?} {:?}", one.app.id, one.app.name, one.version, one.file);
    }
    assert!(!editors.is_empty() && !shell.is_empty() && java.file.is_some() && dock.version.is_some());
}
