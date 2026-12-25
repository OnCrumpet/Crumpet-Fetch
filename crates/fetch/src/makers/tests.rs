use super::*;
use crate::demo::DemoHttp;
use crate::http::Http;
use crate::model::{Asset, SourceKind};
use crate::source::{flathub::Flathub, github::GitHub, Source};
use crate::{Catalog, Platform};
use std::path::Path;
use std::sync::{Arc, Mutex};

const TIDEWAVE: &str = "https://raw.githubusercontent.com/tidewave/tidewave/HEAD/crumpet.json";

/// The demo's GitHub, with files of the test's own in it.
struct With {
    files: Vec<(String, String)>,
    asked: Mutex<Vec<String>>,
}

impl Http for With {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        match self.files.iter().find(|(address, _)| address == url) {
            Some((_, text)) => Ok(text.clone()),
            None => DemoHttp.get(url),
        }
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
}

fn catalog(files: &[(&str, &str)]) -> (Catalog, Arc<With>) {
    let files = files.iter().map(|(url, text)| (url.to_string(), text.to_string())).collect();
    let http = Arc::new(With { files, asked: Mutex::default() });
    let shared: Arc<dyn Http> = http.clone();
    let sources: Vec<Arc<dyn Source>> =
        vec![Arc::new(GitHub::new(shared.clone()).without_lists()), Arc::new(Flathub::new(shared.clone(), Vec::new()))];
    let platform = Platform::preset("linux-x64-debian").unwrap();
    (Catalog::with_sources(platform, shared, sources, Default::default()), http)
}

fn tidewave() -> AppId {
    AppId::new(SourceKind::GitHub, "tidewave/tidewave")
}

#[test]
fn a_projects_page_says_what_its_makers_wrote() {
    let (catalog, http) = catalog(&[(
        TIDEWAVE,
        r#"{ "format": 1, "name": "Tidewave Player", "summary": "Plays\nyour music.",
             "description": "Longer words.", "icon": "art/icon.png",
             "screenshots": ["docs/one shot.png", "https://elsewhere.example/x.png", "../up.png"],
             "categories": ["music", "nonsense"], "min_age": 7, "controls": ["remote"],
             "links": { "bugs": "https://tidewave.example/bugs", "donate": "http://tidewave.example" },
             "something_new": [1, 2] }"#,
    )]);
    let app = catalog.details(&tidewave()).unwrap().summary;
    assert_eq!((app.name.as_str(), app.summary.as_str()), ("Tidewave Player", "Plays your music."));
    assert_eq!(app.categories, ["music"]);
    assert_eq!(app.min_age, Some(7));
    assert!(app.controls.remote && !app.controls.gamepad);
    let raw = "https://raw.githubusercontent.com/tidewave/tidewave/HEAD/";
    assert_eq!(app.icon_url, Some(format!("{raw}art/icon.png")));
    assert!(app.links.contains(&("bugs", "https://tidewave.example/bugs".to_string())));
    assert!(!app.links.iter().any(|(kind, _)| *kind == "donate"), "not at an https address");
    assert_eq!(catalog.pictures(&tidewave()), [format!("{raw}docs/one%20shot.png")]);
    let about = catalog.about(&tidewave()).unwrap().unwrap();
    assert!(about.starts_with("Longer words.\n\n") && about.contains("Getting started"), "{about}");
    // All of that asked for the file once.
    assert_eq!(http.asked.lock().unwrap().iter().filter(|url| *url == TIDEWAVE).count(), 1);
}

#[test]
fn a_project_without_one_is_as_it_was_and_asked_once() {
    let (catalog, http) = catalog(&[]);
    let app = catalog.details(&tidewave()).unwrap().summary;
    assert_eq!(app.name, "tidewave");
    catalog.pictures(&tidewave());
    let asked = http.asked.lock().unwrap();
    assert_eq!(asked.iter().filter(|url| url.ends_with("crumpet.json")).count(), 2, "{asked:?}");
}

#[test]
fn one_app_of_a_project_with_several_is_not_described_by_the_projects_file() {
    let (catalog, http) = catalog(&[(TIDEWAVE, r#"{"name":"Tidewave!"}"#)]);
    let one = AppId::parse("github:tidewave/tidewave#auth").unwrap();
    assert!(one.program().is_some() && catalog.makers(&one).is_none());
    assert!(http.asked.lock().unwrap().is_empty());
    assert!(catalog.makers(&tidewave()).is_some());
}

#[test]
fn one_in_the_github_folder_is_read_too_and_a_broken_one_changes_nothing() {
    let hidden = "https://raw.githubusercontent.com/tidewave/tidewave/HEAD/.github/crumpet.json";
    let name = |file: (&str, &str)| catalog(&[file]).0.details(&tidewave()).unwrap().summary.name;
    assert_eq!(name((hidden, r#"{"name":"Tidewave!"}"#)), "Tidewave!");
    assert_eq!(name((TIDEWAVE, "not json")), "tidewave");
    assert_eq!(name((TIDEWAVE, r#"{"format":2,"name":"Tidewave!"}"#)), "tidewave", "a format from later");
}

#[test]
fn another_apps_name_is_not_taken() {
    assert!(is_its_own_name("Ente Photos", "ente-io/ente"));
    assert!(is_its_own_name("Heroic", "Heroic-Games-Launcher/HeroicGamesLauncher"));
    assert!(!is_its_own_name("Firefox", "somebody/fast-browser"));
    assert!(!is_its_own_name("a", "aa/aa"));
    assert!(!is_its_own_name("", "aa/aa"));
    let (catalog, _) = catalog(&[(TIDEWAVE, r#"{"name":"Firefox"}"#)]);
    assert_eq!(catalog.details(&tidewave()).unwrap().summary.name, "tidewave");
}

fn release(names: &[&str]) -> Vec<Release> {
    let asset = |name: &&str| Asset {
        name: name.to_string(),
        size: 1,
        url: format!("https://x.example/{name}"),
        digest: None,
        info: None,
        adds_source: None,
        classic: false,
    };
    vec![Release {
        version: "1".into(),
        published: String::new(),
        prerelease: false,
        downloads: None,
        notes: String::new(),
        assets: names.iter().map(asset).collect(),
    }]
}

#[test]
fn a_file_is_placed_by_its_makers_only_where_its_name_leaves_it_open() {
    let makers = read(
        r#"{"files":{"tool-*.zip":{"os":"linux","arch":"x86_64"},
                     "tool-1-win64.zip":{"os":"linux"},
                     "*.sha256":{"os":"linux"}}}"#,
    )
    .unwrap();
    let mut releases = release(&["tool-1.zip", "tool-1-windows-x64.zip", "other.zip", "tool-1.zip.sha256"]);
    makers.place(&mut releases);
    let assets = &releases[0].assets;
    let placed = assets[0].info.as_ref().unwrap();
    assert_eq!(placed.os, TargetOs::Known(Os::Linux));
    assert_eq!(placed.arch, TargetArch::One(Arch::X86_64));
    // Its name says Windows, and so it stays.
    assert_eq!(classify(&assets[1].name).unwrap().os, TargetOs::Known(Os::Windows));
    assert!(assets[1].info.is_none() && assets[2].info.is_none() && assets[3].info.is_none(), "{assets:?}");
}

#[test]
fn stars_in_a_files_name_stand_for_anything() {
    assert!(fits("tool-*-x.zip", "Tool-1.2-x.zip"));
    assert!(fits("*", "anything"));
    assert!(fits("a*b*c", "a-b-b-c"));
    assert!(fits("tool", "tool"));
    assert!(!fits("tool", "tools"));
    assert!(!fits("tool-*.zip", "tool-1.tar.gz"));
    assert!(!fits("ab*ba", "aba"), "no letter counts twice");
}

#[test]
fn a_listing_counts_only_when_it_names_the_project_too() {
    let forge =
        AppSummary { homepage: "https://github.com/tidewave/tidewave".into(), ..blank("github:tidewave/tidewave") };
    let theirs = AppSummary { homepage: "https://github.com/tidewave/tidewave/".into(), ..blank("flathub:org.a.B") };
    let others = AppSummary { homepage: "https://firefox.com".into(), ..blank("flathub:org.mozilla.firefox") };
    assert!(crate::merge::names_project(&theirs, &forge));
    assert!(!crate::merge::names_project(&others, &forge));
    let makers =
        read(r#"{"listings":["flathub:org.a.B","github:x/y","flatpak:teapot/org.a.B","own:shop/b","repo:shop/org.a.B","nonsense"]}"#)
            .unwrap();
    assert_eq!(makers.listings().map(|id| id.to_string()).collect::<Vec<_>>(), ["flathub:org.a.B"]);
    assert_eq!(makers.problems(None).iter().filter(|line| line.contains("the listing")).count(), 5);
}

fn blank(id: &str) -> AppSummary {
    AppSummary::new(AppId::parse(id).unwrap(), "App")
}

#[test]
fn whoever_writes_one_is_told_what_is_left_out() {
    let makers = read(
        r#"{"name":"Firefox","icon":"https://x.example/i.png","categories":["nonsense"],"controls":["mind"],
            "links":{"home":"https://x.example","bugs":"x"},"files":{"a":{"os":"beos","arch":"z80"}},
            "listings":["github:a/b"]}"#,
    )
    .unwrap();
    let problems = makers.problems(Some("tidewave/tidewave"));
    assert_eq!(problems.len(), 10, "{problems:#?}");
    let fine = read(r#"{"format":1,"name":"Tidewave","icon":"icon.png","files":{"a":{"os":"linux","arch":"x64"}}}"#);
    assert_eq!(fine.unwrap().problems(Some("tidewave/tidewave")), [""; 0]);
}

#[test]
fn an_age_is_only_ever_raised_and_a_grown_ups_app_is_marked_as_one() {
    let after = |known: Option<u8>, said: u8| {
        let mut app = AppSummary { min_age: known, ..blank("github:a/app") };
        read(&format!(r#"{{"min_age":{said}}}"#)).unwrap().describe(&mut app, |_| None);
        (app.min_age, app.adult)
    };
    assert_eq!(after(Some(16), 3), (Some(16), false));
    assert_eq!(after(None, 12), (Some(12), false));
    assert_eq!(after(None, 18), (Some(18), true));
}

/// A made-up project with these releases, whose `crumpet.json` can be out of reach.
struct Kettle {
    releases: Vec<Release>,
    makers: Mutex<Result<String>>,
    asked: Mutex<u32>,
}

impl Http for Kettle {
    fn get(&self, url: &str) -> Result<String> {
        *self.asked.lock().unwrap() += 1;
        match &*self.makers.lock().unwrap() {
            Ok(text) if text.is_empty() => Err(Error::NotFound(url.into())),
            Ok(text) => Ok(text.clone()),
            Err(_) => Err(Error::Network("offline".into())),
        }
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
}

struct Project(Arc<Kettle>);

impl Source for Project {
    fn kind(&self) -> SourceKind {
        SourceKind::GitHub
    }
    fn available_on(&self, _: &Platform) -> bool {
        true
    }
    fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
        Ok(Vec::new())
    }
    fn summary(&self, _: &str) -> Result<AppSummary> {
        Ok(blank("github:a/app"))
    }
    fn releases(&self, _: &str) -> Result<Vec<Release>> {
        Ok(self.0.releases.clone())
    }
    fn file_address(&self, key: &str, path: &str) -> Option<String> {
        Some(format!("https://x.example/{key}/{path}"))
    }
}

#[test]
fn an_app_its_makers_placed_gets_its_updates() {
    use crate::catalog::UpdateStatus;
    // The name says it is for Linux and not for which processor: arm64 is not guessed.
    let placed = r#"{"files":{"app-*-linux.AppImage":{"os":"linux","arch":"arm64"}}}"#;
    let version = |version: &str, name: &str| Release { version: version.into(), ..release(&[name]).remove(0) };
    let check = |releases: Vec<Release>, makers: Result<String>| {
        let http = Arc::new(Kettle { releases, makers: Mutex::new(makers), asked: Mutex::default() });
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(Project(http.clone()))];
        let platform = Platform::preset("linux-arm64-debian").unwrap();
        let catalog = Catalog::with_sources(platform, http.clone(), sources, Default::default());
        let id = AppId::parse("github:a/app").unwrap();
        let said = catalog.check_update(&id, "1.0");
        let asked = *http.asked.lock().unwrap();
        // The page says the same as the check.
        let page = catalog.details(&id).unwrap();
        let offered = page.unavailable_reason.is_none().then(|| page.release.unwrap().version);
        if let UpdateStatus::Available { version, .. } = &said {
            assert_eq!(offered.as_ref(), Some(version));
        }
        // Out of reach is not kept as an answer: back, it is asked again.
        if http.makers.lock().unwrap().is_err() {
            *http.makers.lock().unwrap() = Ok(placed.into());
            assert!(matches!(catalog.check_update(&id, "1.0"), UpdateStatus::Available { .. }));
        }
        (said, asked)
    };
    let newer = |said: &UpdateStatus| matches!(said, UpdateStatus::Available { version, .. } if version == "2.0");
    let only = || vec![version("2.0", "app-2.0-linux.AppImage"), version("1.0", "app-1.0-linux.AppImage")];
    assert!(newer(&check(only(), Ok(placed.into())).0), "nothing fits by its name alone");
    assert!(matches!(check(only(), Err(Error::Cancelled)).0, UpdateStatus::Unknown(why) if why.contains("offline")));
    assert_eq!(check(only(), Ok(String::new())).0, UpdateStatus::UpToDate, "it has no such file");
    // An older one that fits by its name does not stand for the newest.
    let mixed = || vec![version("2.0", "app-2.0-linux.AppImage"), version("1.0", "app-1.0-linux-arm64.AppImage")];
    assert!(newer(&check(mixed(), Ok(placed.into())).0));
    // Out of reach, what is there by its name is offered; and "up to date" is not said.
    let three = |old: &str| {
        let mut all = mixed();
        all[1] = version(old, &format!("app-{old}-linux-arm64.AppImage"));
        all
    };
    let (said, _) = check(three("1.5"), Err(Error::Cancelled));
    assert!(matches!(said, UpdateStatus::Available { version, .. } if version == "1.5"));
    assert!(matches!(check(mixed(), Err(Error::Cancelled)).0, UpdateStatus::Unknown(_)));
    // A file for another system is nothing its makers could place here.
    let elsewhere = vec![version("2.0", "app-2.0-setup.exe"), version("1.0", "app-1.0-linux-arm64.AppImage")];
    assert_eq!(check(elsewhere, Ok(placed.into())), (UpdateStatus::UpToDate, 0));
    // Where the names say it all, nobody is asked.
    let plain = vec![version("2.0", "app-2.0-linux-arm64.AppImage")];
    let (said, asked) = check(plain, Ok(placed.into()));
    assert!(newer(&said) && asked == 0);
}

#[test]
fn family_mode_goes_by_the_age_its_makers_give() {
    let (mut catalog, _) = catalog(&[(TIDEWAVE, r#"{"min_age":16}"#)]);
    assert!(catalog.details(&tidewave()).is_ok());
    catalog.parental.family_mode = true;
    catalog.parental.up_to_age = Some(12);
    assert!(catalog.details(&tidewave()).unwrap_err().to_string().contains("Family mode"));
}
