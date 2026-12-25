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
fn the_list_that_comes_along_can_be_read_whole() {
    let text = include_str!("../../data/tested.json");
    let held: Value = serde_json::from_str(text).unwrap();
    assert_eq!(Known::parse(text).unwrap().tests.len(), held["tests"].as_array().unwrap().len());
}
