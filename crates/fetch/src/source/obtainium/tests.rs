use super::*;

/// The list as it is today, fetched beforehand (see Scoop's test of the kind).
#[test]
#[ignore = "needs the list, fetched beforehand"]
fn the_real_list_of_obtainium_is_read() {
    let folder = std::path::PathBuf::from(std::env::var("CRUMPET_LISTS").expect("CRUMPET_LISTS"));
    let all = read("", &folder.join("obtainium.tgz")).unwrap();
    println!("{}", all.len());
    all.iter().step_by(30).for_each(|entry| println!("{entry:?}"));
    assert!(all.len() > 150);
}

fn shared(url: &str, settings: &str) -> String {
    serde_json::json!({
        "configs": [{"id": "org.example.lamps", "url": url, "author": "ann", "name": "Lamps", "additionalSettings": settings}],
        "icon": "https://lamps.example/icon.png", "categories": ["utilities"], "description": {"en": "Switches lamps."},
    })
    .to_string()
}

const PROJECT: &str = "https://github.com/ann/lamps";

#[test]
fn an_app_goes_by_its_android_name_and_its_project() {
    let lamps = entry(&shared(PROJECT, "")).unwrap();
    let app = lamps.summary();
    assert_eq!((app.id.to_string().as_str(), app.homepage.as_str()), ("obtainium:org.example.lamps", PROJECT));
    assert_eq!(app.categories, ["utilities"]);
    assert!(lamps.is_its_file("lamps.apk") && !lamps.is_its_file("lamps.zip"));
}

#[test]
fn an_apps_file_is_known_by_what_was_shared() {
    let lamps = entry(&shared(PROJECT, r#"{"apkFilterRegEx": "-full\\.apk$"}"#)).unwrap();
    assert!(lamps.is_its_file("lamps-full.apk") && !lamps.is_its_file("lamps-lite.apk"));
    let not = entry(&shared(PROJECT, r#"{"apkFilterRegEx": "wear", "invertAPKFilter": true}"#)).unwrap();
    assert!(not.is_its_file("lamps.apk") && !not.is_its_file("lamps-wear.apk"));
}

/// The versions and files of the app, of a project whose releases are these.
fn found(
    settings: &str,
    test: &str,
    releases: &'static [(&'static str, &'static str, &'static [&'static str])],
) -> Vec<String> {
    let dir = std::env::temp_dir().join(format!("crumpet-obtainium-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let kept = serde_json::to_vec(&[entry(&shared(PROJECT, settings)).unwrap()]).unwrap();
    std::fs::write(dir.join("obtainium.json"), kept).unwrap();
    let hosts = crate::source::hosts::tests::Lamps::host(releases);
    let obtainium = Obtainium::new(Arc::new(crate::demo::DemoHttp), dir.clone(), hosts);
    let found = obtainium.releases("org.example.lamps").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let one = |release: &Release| {
        release.assets.iter().map(|asset| format!("{} {}", release.version, asset.name)).collect::<Vec<_>>()
    };
    found.iter().flat_map(one).collect()
}

#[test]
fn an_apps_releases_are_told_by_the_names_they_were_given() {
    let releases = &[
        ("v9", "Boats 9", &["app.apk"] as &[&str]),
        ("v8-beta", "Lamps 8", &["app.apk"]),
        ("Lamps-7", "", &["app.apk", "lamps.zip"]),
        ("v6", "Lamps 6", &["app.apk", "wear.apk"]),
        ("v5", "Lamps 5", &["lamps.zip"]),
    ];
    let by_name = r#"{"filterReleaseTitlesByRegEx": "^Lamps", "apkFilterRegEx": "app"}"#;
    assert_eq!(found(by_name, "named", releases), ["Lamps-7 app.apk", "v6 app.apk"]);
    let any = found("", "any", releases);
    assert_eq!(any, ["v9 app.apk", "Lamps-7 app.apk", "v6 app.apk", "v6 wear.apk"]);
    let tests = found(r#"{"includePrereleases": true}"#, "tests", releases);
    assert!(tests.contains(&"v8-beta app.apk".to_string()));
}

/// (A Linux that runs Android apps asks more of a file than this list says.)
#[test]
fn it_is_for_android_alone() {
    let obtainium = Obtainium::new(Arc::new(crate::demo::DemoHttp), std::env::temp_dir(), Hosts::default());
    let mut desk = Platform::preset("linux-x64-arch").unwrap();
    desk.linux.iter_mut().for_each(|linux| linux.android = true);
    assert!(desk.runs_android() && !obtainium.available_on(&desk));
    assert!(obtainium.available_on(&Platform::preset("android-arm64").unwrap()));
}

#[test]
fn what_is_somebodys_changed_copy_or_a_game_or_cannot_be_gone_by_is_left_out() {
    assert!(entry(&shared(PROJECT, "")).is_some());
    assert!(entry(&shared(PROJECT, "").replace("ann/lamps", "bob/lamps-patched")).is_none());
    assert!(entry(&shared(PROJECT, "").replace("Switches lamps.", "Lamps, modded.")).is_none());
    assert!(entry(&shared(PROJECT, "").replace("utilities", "games")).is_none());
    assert!(entry(&shared(PROJECT, "").replace("org.example.lamps", "com.android.webview")).is_none());
    assert!(entry(&shared("https://lamps.example/download", "")).is_none(), "a website");
    assert!(entry(&shared(PROJECT, r#"{"apkFilterRegEx": "^(?!wear)"}"#)).is_none(), "a pattern that is not read here");
    assert!(entry(&shared(PROJECT, r#"{"trackOnly": true}"#)).is_none());
}

#[test]
fn a_collection_of_other_peoples_apps_is_left_out() {
    let dir = std::env::temp_dir().join(format!("crumpet-obtainium-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("list.tgz");
    let mut tar =
        tar::Builder::new(flate2::write::GzEncoder::new(std::fs::File::create(&file).unwrap(), Default::default()));
    let mut add = |id: &str, url: &str| {
        let text = shared(url, "").replace("org.example.lamps", id);
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        tar.append_data(&mut header, format!("top/public/data/apps/simple/{id}.json"), text.as_bytes()).unwrap();
    };
    add("org.example.lamps", PROJECT);
    for n in 0..5 {
        add(&format!("com.maker{n}.app"), "https://github.com/bob/everything");
    }
    tar.into_inner().unwrap().finish().unwrap();
    let found = read("", &file).unwrap();
    assert_eq!(found.iter().map(|entry| entry.package.as_str()).collect::<Vec<_>>(), ["org.example.lamps"]);
}
