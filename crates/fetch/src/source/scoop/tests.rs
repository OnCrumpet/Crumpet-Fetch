use super::*;

/// The lists as they are today, fetched beforehand into the folder that `CRUMPET_LISTS`
/// names, as `<list>.tgz`: `cargo test -p crumpet-fetch -- --ignored the_real_lists --nocapture`.
#[test]
#[ignore = "needs the lists, fetched beforehand"]
fn the_real_lists_of_scoop_are_read() {
    let folder = std::path::PathBuf::from(std::env::var("CRUMPET_LISTS").expect("CRUMPET_LISTS"));
    let mut all: Vec<Entry> = Vec::new();
    for (list, _) in LISTS {
        let found = read(list, &folder.join(format!("{list}.tgz"))).unwrap();
        println!("{list}: {}, {} with a window", found.len(), found.iter().filter(|e| !e.title.is_empty()).count());
        all.extend(found);
    }
    println!("kept in {} bytes", serde_json::to_vec(&all).unwrap().len());
    for query in ["vlc", "firefox", "7zip", "ripgrep", "visual studio code", "notepad++", "python", "obs", "autoruns"] {
        let found = best(&all, query, 5, |e| (e.shown_name(), &e.name, &e.about, e.wanted()));
        println!(
            "{query}: {:?}",
            found.iter().map(|e| format!("{} ({})", e.shown_name(), e.key())).collect::<Vec<_>>()
        );
    }
    assert!(all.len() > 4_000);
}

const HARBOR: &str = r#"{
    "version": "3.2.1",
    "description": "Draws maps\n of harbors",
    "homepage": "https://harbor.example/",
    "license": {"identifier": "MIT", "url": "https://harbor.example/licence"},
    "architecture": {
        "64bit": {"url": "https://github.com/ann/harbor/releases/download/v3.2.1/harbor-win64.zip", "hash": "00"},
        "arm64": {"url": "https://github.com/ann/harbor/releases/download/v3.2.1/harbor-arm.zip", "hash": "00"}
    },
    "shortcuts": [["bin\\setup.exe", "Harbor Settings"], ["harbor.exe", "Maps\\Harbor", "--new"]],
    "checkver": {"github": "https://github.com/ann/harbor"}
}"#;

#[test]
fn an_entry_says_what_it_is_called_and_which_project_it_is_from() {
    let harbor = entry("extras", "harbor", HARBOR).unwrap();
    let app = harbor.summary();
    assert_eq!(app.id.to_string(), "scoop:extras/harbor");
    // Its name in the Start menu, not the folder it is in there, nor its settings'.
    assert_eq!(app.name, "Harbor");
    assert_eq!(app.summary, "Draws maps of harbors");
    assert_eq!(app.version.as_deref(), Some("3.2.1"));
    assert_eq!(app.license.as_deref(), Some("MIT"));
    assert_eq!(app.links, [(crate::merge::NAMED, "https://github.com/ann/harbor".to_string())], "named once");
    // Not for a 32-bit Windows; an ARM one runs both.
    assert!(harbor.fits(Arch::X86_64) && harbor.fits(Arch::Aarch64) && !harbor.fits(Arch::X86));
}

/// Scoop stops half way through one of these for a person who is no administrator.
#[test]
fn a_program_that_asks_for_an_administrator_is_not_listed() {
    for step in
        [r#""post_install": ["if (!(is_admin)) { error 'no'; break }"]"#, r#""installer": {"script": "is_admin"}"#]
    {
        let asking = HARBOR.replacen("\"version\"", &format!("{step}, \"version\""), 1);
        assert!(entry("extras", "harbor", &asking).is_none(), "{step}");
    }
}

/// The same said for one processor alone.
#[test]
fn a_program_that_asks_for_an_administrator_on_one_processor_is_not_listed_either() {
    let asking = HARBOR.replacen("\"arm64\": {", "\"arm64\": {\"pre_install\": \"if (!(is_admin)) {}\", ", 1);
    assert!(asking != HARBOR && entry("extras", "harbor", &asking).is_none());
}

/// Every program from Scoop is said to be checked: one Scoop would not check is not there.
#[test]
fn a_program_scoop_does_not_check_is_not_listed() {
    let listed = |text: &str| entry("extras", "harbor", text).is_some();
    assert!(!listed(&HARBOR.replace("3.2.1\",\n    \"desc", "nightly\",\n    \"desc")));
    assert!(!listed(&HARBOR.replacen(", \"hash\": \"00\"", "", 1)), "for one processor of two");
    assert!(!listed(&HARBOR.replacen("\"hash\": \"00\"", "\"hash\": \"\"", 1)));
    let plain = |hash: &str| {
        format!(r#"{{"version": "1", "url": ["https://a.example/a.zip", "https://a.example/b.zip"]{hash}}}"#)
    };
    assert!(listed(&plain(r#", "hash": ["00", "01"]"#)));
    assert!(!listed(&plain(r#", "hash": ["00"]"#)) && !listed(&plain("")));
    // Said once for every processor.
    let shared = r#"{"version": "1", "hash": "00", "architecture": {"64bit": {"url": "https://a.example/a.zip"}}}"#;
    assert!(listed(shared));
}

#[test]
fn an_entry_is_only_of_a_list_that_is_read_and_named_plainly() {
    assert!(entry("somebodys", "harbor", HARBOR).is_none());
    for name in ["", "-harbor", "har bor", "../harbor", "harbor;calc"] {
        assert!(entry("extras", name, HARBOR).is_none(), "{name}");
    }
}

fn scoop_with(entries: &[(&str, &str, &str)], name: &str) -> (Scoop, PathBuf) {
    struct Nowhere;
    impl Http for Nowhere {
        fn get(&self, _: &str) -> Result<String> {
            Err(Error::Network("no connection".into()))
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::Network("no connection".into()))
        }
    }
    let dir = std::env::temp_dir().join(format!("crumpet-scoop-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("lists")).unwrap();
    for (list, _) in LISTS {
        let mine: Vec<Entry> = entries
            .iter()
            .filter(|(of, ..)| *of == list)
            .filter_map(|(of, name, text)| entry(of, name, text))
            .collect();
        std::fs::write(dir.join("lists").join(format!("{list}.json")), serde_json::to_vec(&mine).unwrap()).unwrap();
    }
    let platform = Platform::preset("windows-x64").unwrap();
    let scoop = Scoop::new(Arc::new(Nowhere), dir.join("lists"), &platform);
    (scoop.installed_under(&dir.join("scoop"), &dir.join("menu")), dir)
}

#[test]
fn what_scoop_installed_is_known_with_the_list_it_came_from() {
    let bare = r#"{"version": "1.0", "homepage": "https://quay.example/", "license": "MIT"}"#;
    let all = [("extras", "harbor", HARBOR), ("versions", "harbor", HARBOR), ("main", "quay", bare)];
    let (scoop, dir) = scoop_with(&all, "installed");
    assert!(scoop.installed_apps().is_empty() && scoop.on_device("extras/harbor").is_none());

    // As Scoop names them now, and as it did before version 0.6.
    let put = |name: &str, list: &str, version: &str, now: &str| {
        let here = dir.join("scoop/apps").join(name).join("current");
        std::fs::create_dir_all(&here).unwrap();
        // (Scoop writes the first with a mark at its start on some Windows.)
        std::fs::write(here.join(format!("{now}manifest.json")), format!("\u{feff}{{\"version\": \"{version}\"}}"))
            .unwrap();
        std::fs::write(here.join(format!("{now}install.json")), format!("{{\"bucket\": \"{list}\"}}")).unwrap();
    };
    put("harbor", "extras", "3.1.0", "scoop-");
    put("quay", "main", "1.0", "");
    let link = dir.join("menu/Scoop Apps/Harbor.lnk");
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::fs::write(&link, "").unwrap();

    // The one with a window; the other is for the command line, and known all the same.
    let there = scoop.installed_apps();
    assert_eq!(there.len(), 1);
    assert_eq!((there[0].key.as_str(), there[0].entry.as_ref()), ("extras/harbor", Some(&link)));
    assert_eq!(scoop.on_device("extras/harbor"), Some(("3.1.0".into(), Some(link))));
    assert_eq!(scoop.on_device("main/quay"), Some(("1.0".into(), None)));
    assert_eq!(scoop.on_device("versions/harbor"), None, "it is the other list's");

    // Found once, from the first list that has it, with the version that is here.
    let found = scoop.search("harbor", 9).unwrap();
    assert_eq!(found.iter().map(|app| app.id.key.as_str()).collect::<Vec<_>>(), ["extras/harbor"]);
    assert_eq!(found[0].installed_version.as_deref(), Some("3.1.0"));
    assert_eq!(
        scoop.versions(&["extras/harbor".into(), "extras/none".into()]),
        [("extras/harbor".into(), "3.2.1".into())]
    );
}

#[test]
fn what_is_offered_is_installed_by_scoop_from_its_list() {
    let (scoop, _) = scoop_with(&[("extras", "harbor", HARBOR)], "offered");
    let release = scoop.releases("extras/harbor").unwrap().remove(0);
    assert_eq!(release.version, "3.2.1");
    let asset = &release.assets[0];
    let windows = Platform::preset("windows-x64").unwrap();
    let plan = crate::plan::plan(asset, asset.info.as_ref().unwrap(), &windows);
    assert_eq!(plan.command.as_deref(), Some("scoop install extras/harbor"));
    assert_eq!(plan.action, crate::plan::Action::RunCommand);
    assert!(scoop.releases("extras/none").is_err());
    // Nothing for a processor it is not built for, in a search or on its page.
    let narrow = HARBOR.replace("\"64bit\"", "\"arm64\"");
    let (scoop, _) = scoop_with(&[("extras", "harbor", &narrow)], "narrow");
    assert!(scoop.search("harbor", 9).unwrap().is_empty() && scoop.releases("extras/harbor").unwrap().is_empty());
}
