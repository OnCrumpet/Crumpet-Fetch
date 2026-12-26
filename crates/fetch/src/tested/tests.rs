use super::*;
use crate::error::{Error, Result as Fetched};

thread_local! {
    /// The tests one test wants in use. Its own thread's only, so the others running
    /// beside it search as they always did.
    pub(crate) static FOR_THIS_TEST: std::cell::RefCell<Option<Arc<Known>>> = const { std::cell::RefCell::new(None) };
}

const APP: &str = "flathub:org.example.Kestrel";
/// Christmas Day 2026, at noon.
const NOW: u64 = 1_798_200_000;

fn test(date: &str, device: &str, system: &str, result: Outcome) -> Test {
    Test {
        format: 1,
        id: Test::id_for(date, APP, device),
        app: APP.into(),
        name: "Kestrel".into(),
        version: "1.4.0".into(),
        device: device.into(),
        system: system.into(),
        machine: Machine::Virtual,
        by: Tester::Ai,
        date: date.into(),
        result,
        notes: if result == Outcome::Works { String::new() } else { "It closed as it started.".into() },
        withdrawn: None,
        fetch: None,
    }
}

fn fedora(date: &str, result: Outcome) -> Test {
    test(date, "linux-x64-fedora", "Fedora Linux 43", result)
}

fn mark_on(device: &str, offered: Option<&str>, tests: Vec<Test>) -> Option<Mark> {
    let known = Known { tests };
    known.mark(&AppId::parse(APP).unwrap(), offered, &Platform::preset(device).unwrap(), NOW)
}

#[test]
fn a_pass_is_a_mark_only_on_a_device_like_the_one_it_was_done_on() {
    let on = |device| mark_on(device, None, vec![fedora("2026-12-20", Outcome::Works)]);
    assert_eq!(on("linux-x64-fedora"), Some(Mark::Tested("Fedora Linux".into())));
    assert_eq!(on("linux-x64-arch"), Some(Mark::TestedNear("Linux".into())));
    let windows = vec![test("2026-12-20", "windows-x64", "Windows 11", Outcome::Works)];
    assert_eq!(mark_on("windows-x64", None, windows), Some(Mark::Tested("Windows 11".into())));
    let ubuntu = vec![test("2026-12-20", "linux-arm64-debian", "Ubuntu 26.04", Outcome::Works)];
    assert_eq!(mark_on("linux-arm64-debian", None, ubuntu.clone()), Some(Mark::Tested("Ubuntu".into())));
    let phone = Platform {
        form_factor: Platform::preset("linux-arm64-debian").unwrap().form_factor,
        ..Platform::preset("ubuntu-touch").unwrap()
    };
    assert_eq!(ubuntu[0].reach(&phone), Reach::Elsewhere, "Ubuntu Touch has apps of its own");
    for other in
        ["linux-arm64-debian", "linux-x64-alpine", "linux-tv", "steam-deck-desktop", "windows-x64", "android-arm64"]
    {
        assert_eq!(on(other), None, "{other}");
    }
}

#[test]
fn a_test_is_of_the_copy_it_was_done_with() {
    let known = Known { tests: vec![fedora("2026-12-20", Outcome::Works)] };
    let here = Platform::preset("linux-x64-fedora").unwrap();
    for other in ["dnf:kestrel", "fdroid:org.example.Kestrel"] {
        assert_eq!(known.mark(&AppId::parse(other).unwrap(), None, &here, NOW), None, "{other}");
    }
}

#[test]
fn a_pass_counts_for_half_a_year() {
    let on = |date| mark_on("linux-x64-fedora", None, vec![fedora(date, Outcome::Works)]);
    assert!(on("2026-06-25").is_some());
    assert_eq!(on("2026-06-24"), None);
    // The device's clock is behind.
    assert!(on("2027-01-03").is_some());
}

#[test]
fn a_failure_counts_only_against_the_version_that_failed() {
    let on = |offered| mark_on("linux-x64-fedora", offered, vec![fedora("2026-12-20", Outcome::Fails)]);
    assert_eq!(on(Some("1.4.0")), Some(Mark::Failed));
    assert_eq!(on(Some("v1.4.0")), Some(Mark::Failed));
    assert_eq!(on(Some("1.4.1")), None);
    // Nobody says which version is offered: nothing is held against it.
    assert_eq!(on(None), None);
    // On another kind of Linux it says too little to warn of.
    assert_eq!(mark_on("linux-x64-arch", Some("1.4.0"), vec![fedora("2026-12-20", Outcome::Fails)]), None);
}

#[test]
fn the_newest_test_counts_and_a_withdrawn_one_does_not() {
    let (old, new) = (fedora("2026-12-01", Outcome::Works), fedora("2026-12-20", Outcome::Fails));
    let on = |tests| mark_on("linux-x64-fedora", Some("1.4.0"), tests);
    assert_eq!(on(vec![old.clone(), new.clone()]), Some(Mark::Failed));
    // Two of one day: what went wrong is what to know.
    let day = |result| fedora("2026-12-20", result);
    assert_eq!(on(vec![day(Outcome::Works), day(Outcome::Fails)]), Some(Mark::Failed));
    let withdrawn = Test { withdrawn: Some("The machine was out of room.".into()), ..new };
    assert_eq!(on(vec![old, withdrawn]), Some(Mark::Tested("Fedora Linux".into())));
}

#[test]
fn a_page_tells_each_device_once_the_nearest_first() {
    let known = Known {
        tests: vec![
            test("2026-12-24", "windows-x64", "Windows 11", Outcome::Works),
            fedora("2026-01-02", Outcome::Works),
            fedora("2025-12-02", Outcome::Fails),
        ],
    };
    let here = Platform::preset("linux-x64-fedora").unwrap();
    let told = known.told(&AppId::parse(APP).unwrap(), Some("1.5"), &here, NOW);
    let brief: Vec<_> = told.iter().map(|t| (t.test.device.as_str(), t.reach, t.past)).collect();
    assert_eq!(brief, [("linux-x64-fedora", Reach::Like, true), ("windows-x64", Reach::Elsewhere, false)]);
    assert_eq!(
        told[0].sentences(),
        [
            "An AI tester tried version 1.4.0 on a virtual machine with Fedora Linux 43.",
            "It worked.",
            "That is over six months ago.",
            "Your own device was not part of the test.",
        ]
    );
}

#[test]
fn the_version_offered_counts_before_a_newer_test_of_another() {
    let of = |version: &str, date, result| Test { version: version.into(), ..fedora(date, result) };
    let on = |offered, tests: &[Test]| mark_on("linux-x64-fedora", offered, tests.to_vec());
    let mended = [of("1.4.0", "2026-12-01", Outcome::Fails), of("1.5", "2026-12-20", Outcome::Works)];
    let passed = Some(Mark::Tested("Fedora Linux".into()));
    assert_eq!(on(Some("1.4.0"), &mended), Some(Mark::Failed));
    assert_eq!(on(Some("1.5"), &mended), passed);
    assert_eq!(on(None, &mended), passed);
    let broken = [of("1.4.0", "2026-12-01", Outcome::Works), of("1.5", "2026-12-20", Outcome::Fails)];
    assert_eq!(on(Some("1.4.0"), &broken), passed);
    assert_eq!(on(Some("1.5"), &broken), Some(Mark::Failed));
    // Neither was tried: the newest says it did not work, so nothing is promised.
    assert_eq!(on(Some("1.6"), &broken), None);
    // One of this version that is too old to count hides no newer one.
    let long_ago = [of("1.4.0", "2025-12-01", Outcome::Works), of("1.5", "2026-12-20", Outcome::Works)];
    assert_eq!(on(Some("1.4.0"), &long_ago), passed);
    let here = Platform::preset("linux-x64-fedora").unwrap();
    let told = Known { tests: long_ago.to_vec() }.told(&AppId::parse(APP).unwrap(), Some("1.4.0"), &here, NOW);
    assert_eq!((told[0].test.version.as_str(), told[0].past), ("1.5", false));
}

#[test]
fn a_packages_version_is_the_apps_own_with_more_in_it() {
    let here = Platform::preset("linux-x64-fedora").unwrap();
    let mark = |app: &str, tried: &str, offered| {
        let test = Test { app: app.into(), version: tried.into(), ..fedora("2026-12-20", Outcome::Fails) };
        Known { tests: vec![test] }.mark(&AppId::parse(app).unwrap(), Some(offered), &here, NOW)
    };
    for offered in
        ["1.4.0", "1.4.0-1.fc43", "2:1.4.0-3", "1.4.0-1ubuntu2", "1.4.0+dfsg1-1", "1:1.4.0+build2-0ubuntu0.24.04.1"]
    {
        assert_eq!(mark("dnf:kestrel", "1.4.0", offered), Some(Mark::Failed), "{offered}");
    }
    for another in ["1.4.1-1.fc43", "1.4.0-0.1.rc1.fc43", "1.4.0+git20260101-1"] {
        assert_eq!(mark("dnf:kestrel", "1.4.0", another), None, "{another}");
    }
    // Who wrote the package's whole version meant that package.
    assert_eq!(mark("dnf:kestrel", "1.4.0-1.fc43", "1.4.0-2.fc43"), None);
    // Elsewhere what follows is the maker's own: a test build is not the release.
    assert_eq!(mark("github:kestrel-sh/kestrel", "1.4.0", "1.4.0-beta2"), None);
}

#[test]
fn an_old_pass_here_hides_no_fresh_one_nearby_but_a_failure_does() {
    let nearby = test("2026-12-20", "linux-x64-debian", "Ubuntu 26.04", Outcome::Works);
    let on = |here| mark_on("linux-x64-fedora", Some("1.5"), vec![here, nearby.clone()]);
    assert_eq!(on(fedora("2026-04-20", Outcome::Works)), Some(Mark::TestedNear("Linux".into())));
    assert_eq!(on(fedora("2026-12-01", Outcome::Fails)), None);
    // One that a later pass here has answered is over.
    let mended = vec![fedora("2026-01-01", Outcome::Fails), fedora("2026-05-01", Outcome::Works), nearby.clone()];
    assert_eq!(mark_on("linux-x64-fedora", Some("1.5"), mended), Some(Mark::TestedNear("Linux".into())));
}

#[test]
fn a_handheld_is_the_same_one_whichever_way_it_is_used() {
    let deck = vec![test("2026-12-20", "steam-deck-desktop", "SteamOS 3.7", Outcome::Works)];
    assert_eq!(mark_on("steam-deck-desktop", None, deck.clone()), Some(Mark::Tested("SteamOS".into())));
    assert_eq!(mark_on("steam-deck", None, deck), Some(Mark::TestedNear("Linux".into())));
}

#[test]
fn a_failed_build_without_a_number_is_not_held_against_the_next() {
    let nightly = Test { version: "nightly".into(), ..fedora("2026-12-20", Outcome::Fails) };
    assert_eq!(mark_on("linux-x64-fedora", Some("nightly"), vec![nightly.clone()]), None);
    let here = Platform::preset("linux-x64-fedora").unwrap();
    let told = Known { tests: vec![nightly] }.told(&AppId::parse(APP).unwrap(), Some("nightly"), &here, NOW);
    assert!(!told[0].past, "nobody knows whether it is another");
}

#[test]
fn two_tests_of_one_day_are_both_kept() {
    let first = fedora("2026-12-20", Outcome::Fails);
    let second =
        Test { id: format!("{}-2", first.id), version: "1.4.1".into(), ..fedora("2026-12-20", Outcome::Works) };
    assert_eq!(second.problem(), None);
    assert_eq!(Known::parse(&as_list(&[first.clone(), second])).unwrap().tests.len(), 2);
    for wrong in ["-1", "-02", "-x", "2"] {
        assert!(Test { id: format!("{}{wrong}", first.id), ..first.clone() }.problem().is_some(), "{wrong}");
    }
}

#[test]
fn a_test_for_newer_copies_says_so_in_the_list() {
    let test = |fetch: &str| Test { fetch: Some(fetch.into()), ..fedora("2026-12-20", Outcome::Works) };
    assert!(Known::parse(&as_list(&[test(">=99.0.0")])).unwrap().tests.is_empty());
    assert_eq!(Known::parse(&as_list(&[test(">=0.1.0")])).unwrap().tests.len(), 1);
    assert!(test("soon").problem().is_some());
}

#[test]
fn a_misspelt_word_is_noticed_by_the_writer_and_passed_by_by_a_reader() {
    let folder = folder("misspelt");
    let test = fedora("2026-12-20", Outcome::Works);
    let mut value = serde_json::to_value(&test).unwrap();
    value["withdrawnn"] = "The machine was out of room.".into();
    let path = folder.join(format!("{}.json", test.id));
    std::fs::write(&path, value.to_string()).unwrap();
    assert!(read_file(&path, NOW).unwrap_err().contains("withdrawnn"));
    let list = serde_json::json!({ "format": 2, "tests": [value] }).to_string();
    assert_eq!(Known::parse(&list).unwrap().tests.len(), 1);
    // Every word it does have is known.
    let full = Test { notes: "x".into(), withdrawn: Some("x".into()), fetch: Some("*".into()), ..test };
    let mut words: Vec<String> = serde_json::to_value(full).unwrap().as_object().unwrap().keys().cloned().collect();
    let mut keys = KEYS.map(String::from).to_vec();
    words.sort();
    keys.sort();
    assert_eq!(words, keys);
}

#[test]
fn a_failure_is_past_only_where_another_version_is_known_to_be_offered() {
    let known = Known { tests: vec![fedora("2026-12-20", Outcome::Fails)] };
    let here = Platform::preset("linux-x64-fedora").unwrap();
    let past = |offered| known.told(&AppId::parse(APP).unwrap(), offered, &here, NOW)[0].past;
    assert!(past(Some("1.5")));
    assert!(!past(Some("1.4.0")));
    assert!(!past(None));
}

#[test]
fn every_device_a_test_can_name_is_told_apart_from_the_rest() {
    for name in PRESETS {
        let found = device_of(&Platform::preset(name).unwrap()).unwrap();
        let (one, other) = (Platform::preset(name).unwrap(), Platform::preset(found).unwrap());
        assert_eq!(reach(&one, &other), Reach::Like, "{name} and {found}");
    }
    assert_eq!(device_of(&Platform::preset("linux-x64-fedora").unwrap()), Some("linux-x64-fedora"));
    assert_eq!(device_of(&Platform::preset("windows-server-x64").unwrap()), Some("windows-server-x64"));
    assert_eq!(device_of(&Platform::preset("linux-tv-fedora").unwrap()), Some("linux-tv-fedora"));
}

#[test]
fn a_test_that_is_not_in_shape_says_why() {
    let good = fedora("2026-12-20", Outcome::Works);
    assert_eq!(good.problem(), None);
    let bad = [
        Test { format: 2, ..good.clone() },
        Test { app: "kestrel".into(), ..good.clone() },
        Test { device: "amiga".into(), ..good.clone() },
        Test { id: "other".into(), ..good.clone() },
        Test { version: "  ".into(), ..good.clone() },
        Test { notes: "One line\nand another".into(), ..good.clone() },
        Test { result: Outcome::Fails, ..good.clone() },
        Test { withdrawn: Some(String::new()), ..good.clone() },
        fedora("2026-02-30", Outcome::Works),
        fedora("2026-2-3", Outcome::Works),
        fedora("2026-12-20T10", Outcome::Works),
    ];
    for test in bad {
        assert!(test.problem().is_some(), "{test:?}");
    }
}

#[test]
fn what_is_far_too_long_is_no_list_of_ours() {
    let list = as_list(&[fedora("2026-12-20", Outcome::Works)]);
    assert!(Known::parse(&list).is_some());
    assert!(Known::parse(&(list + &" ".repeat(LONGEST_LIST))).is_none());
}

#[test]
fn one_bad_test_does_not_lose_the_rest() {
    let good = fedora("2026-12-20", Outcome::Works);
    let mut list: Value = serde_json::from_str(&as_list(std::slice::from_ref(&good))).unwrap();
    let mut broken = list["tests"][0].clone();
    broken["id"] = "broken".into();
    let mut newer = list["tests"][0].clone();
    newer["result"] = "exploded".into();
    let tests = list["tests"].as_array_mut().unwrap();
    tests.insert(0, broken);
    tests.insert(0, newer);
    tests.insert(0, Value::Null);
    assert_eq!(Known::parse(&list.to_string()).unwrap().tests, [good]);
    assert!(Known::parse("<html>").is_none());
    assert!(Known::parse(&" ".repeat(LONGEST_LIST + 1)).is_none());
}

/// A folder of a test's own, empty.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("crumpet-tested-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Web(Option<String>);

impl Http for Web {
    fn get(&self, _url: &str) -> Fetched<String> {
        self.0.clone().ok_or_else(|| Error::NotFound("offline".into()))
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Fetched<String> {
        Err(Error::NotFound(url.into()))
    }
}

#[test]
fn the_list_is_fetched_once_a_day_and_the_last_good_one_kept() {
    let dir = folder("list");
    let list = |tests: &[Test]| Web(Some(as_list(tests)));
    let one = fedora("2026-12-20", Outcome::Works);
    let count = |web: &Web| read_list(web, &dir).map(|known| known.tests.len());
    assert_eq!(count(&Web(None)), None);
    assert_eq!(count(&list(std::slice::from_ref(&one))), Some(1));
    // Within the day the kept one is used, whatever is published.
    assert_eq!(count(&list(&[])), Some(1));
    let old = SystemTime::now() - MAX_AGE * 2;
    let file = std::fs::File::options().write(true).open(dir.join("tested.json")).unwrap();
    file.set_modified(old).unwrap();
    assert_eq!(count(&Web(None)), Some(1));
    assert_eq!(count(&Web(Some("<html>".into()))), Some(1));
    assert_eq!(count(&list(&[])), Some(0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_is_named_after_its_test_and_not_from_tomorrow() {
    let dir = folder("files");
    let write = |name: &str, test: &Test| {
        std::fs::write(dir.join(name), serde_json::to_string(test).unwrap()).unwrap();
    };
    let good = fedora("2026-12-20", Outcome::Works);
    write(&format!("{}.json", good.id), &good);
    write("other.json", &good);
    let later = fedora("2027-01-01", Outcome::Works);
    write(&format!("{}.json", later.id), &later);
    let (tests, bad) = read_folder(&dir, NOW).unwrap();
    assert_eq!((tests, bad.len()), (vec![good], 2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_client_hears_whether_the_list_is_another() {
    let app = "flathub:org.example.OnlyHere";
    let one = Test {
        app: app.into(),
        id: Test::id_for("2026-12-20", app, "ios"),
        ..test("2026-12-20", "ios", "iOS 26", Outcome::Works)
    };
    let dir = folder("news");
    assert!(load(&Web(Some(as_list(&[one]))), &dir), "it is new");
    assert!(!load(&Web(None), &dir), "and then it is known");
}

#[test]
fn the_list_that_comes_along_can_be_read_whole() {
    let text = include_str!("../../data/tested.json");
    let held: Value = serde_json::from_str(text).unwrap();
    assert_eq!(Known::parse(text).unwrap().tests.len(), held["tests"].as_array().unwrap().len());
}

fn line_on(offered: Option<&str>, tests: Vec<Test>) -> (Option<Mark>, String) {
    let here = Platform::preset("linux-x64-fedora").unwrap();
    let page = Known { tests }.page(&AppId::parse(APP).unwrap(), offered, &here, NOW).unwrap();
    (page.mark, page.line)
}

#[test]
fn a_page_does_not_keep_quiet_about_a_failure_here_of_another_version() {
    let failed = fedora("2026-12-20", Outcome::Fails);
    let elsewhere = test("2026-12-20", "windows-x64", "Windows 11", Outcome::Works);
    let said = "Version 1.4.0 did not work on a device like yours";
    for offered in [Some("1.5"), None, Some("nightly")] {
        assert_eq!(line_on(offered, vec![failed.clone()]), (None, said.into()), "{offered:?}");
        assert_eq!(line_on(offered, vec![elsewhere.clone(), failed.clone()]), (None, said.into()), "{offered:?}");
    }
    assert_eq!(line_on(None, vec![elsewhere.clone()]), (None, "It worked on Windows 11".into()));
    // On a neighbour of this system it is told too, before what worked further off.
    let nearby = test("2026-12-20", "linux-x64-debian", "Ubuntu 26.04", Outcome::Fails);
    let said = "It did not work on Ubuntu 26.04";
    assert_eq!(line_on(Some("1.4.0"), vec![elsewhere, nearby.clone()]), (None, said.into()));
    assert_eq!(line_on(Some("1.5"), vec![nearby]), (None, "Not on a device like yours lately".into()));
    let phone = test("2026-12-20", "android-arm64", "Android 16", Outcome::Fails);
    assert_eq!(line_on(Some("1.4.0"), vec![phone]), (None, "It did not work on Android 16".into()));
    let old = fedora("2026-01-20", Outcome::Works);
    assert_eq!(line_on(None, vec![old]), (None, "Not on a device like yours lately".into()));
}

#[test]
fn a_page_names_who_did_the_test_that_counts() {
    let old = Test { by: Tester::Person, ..fedora("2026-01-20", Outcome::Works) };
    let nearby = test("2026-12-20", "linux-x64-debian", "Ubuntu 26.04", Outcome::Works);
    let near = Some(Mark::TestedNear("Linux".into()));
    assert_eq!(line_on(None, vec![old.clone(), nearby]), (near, "Tried by an AI tester".into()));
    let fresh = Test { date: "2026-12-20".into(), ..old };
    assert_eq!(line_on(None, vec![fresh]).1, "Tried by a person");
    let noted = fedora("2026-12-20", Outcome::WorksWithNotes);
    assert_eq!(line_on(None, vec![noted]).1, "Tried by an AI tester, who left a note");
}

#[test]
fn letters_nobody_sees_are_refused() {
    for letter in ['\u{202e}', '\u{61c}', '\u{2066}', '\u{200b}', '\u{2028}', '\n'] {
        let turned =
            Test { notes: format!("It opens{letter}slowly."), ..fedora("2026-12-20", Outcome::WorksWithNotes) };
        assert!(turned.problem().is_some(), "{letter:?}");
    }
    let accents = Test { notes: "Ça marche, 日本語も。".into(), ..fedora("2026-12-20", Outcome::WorksWithNotes) };
    assert_eq!(accents.problem(), None);
}
