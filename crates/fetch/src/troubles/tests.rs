use super::*;

/// The same files the inbox's own tests send it (`examples/` in crumpet-reports).
const EXAMPLES: [&str; 5] = [
    include_str!("examples/crash.json"),
    include_str!("examples/install.json"),
    include_str!("examples/problem.json"),
    include_str!("examples/crash-longest.json"),
    include_str!("examples/install-longest.json"),
];

fn maker() -> Maker {
    Maker {
        app: "market",
        version: "0.12.0".into(),
        package: "AppImage".into(),
        system: "Fedora Linux 43 (Kinoite)".into(),
        processor: "x86_64".into(),
        layout: "desktop".into(),
    }
}

fn crash() -> Report {
    maker().crash("index out of bounds: the len is 3 but the index is 7", "crates/app/src/library.rs", 214, "library")
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("crumpet-troubles-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn reports(name: &str) -> Reports {
    Reports::new(&folder(name), "https://reports.example").unwrap()
}

/// An inbox that says this to everything, and what it was sent.
struct Inbox(&'static str, Mutex<Vec<(String, serde_json::Value)>>);

impl Inbox {
    fn that_says(said: &'static str) -> Inbox {
        Inbox(said, Mutex::default())
    }
    fn was_sent(&self) -> Vec<(String, serde_json::Value)> {
        self.1.lock().unwrap().clone()
    }
}

impl Http for Inbox {
    fn get(&self, _: &str) -> Result<String> {
        panic!("a report asks for nothing")
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        panic!("a report downloads nothing")
    }
    fn submit_json(&self, url: &str, body: &str) -> Result<String> {
        self.1.lock().unwrap().push((url.to_string(), serde_json::from_str(body).unwrap()));
        match self.0 {
            "" => Err(Error::Network("No connection.".into())),
            said => Ok(said.to_string()),
        }
    }
}

const TAKEN: &str = r#"{"ok":true}"#;

#[test]
fn a_report_has_the_form_the_inbox_takes() {
    for example in EXAMPLES {
        let report: Report = serde_json::from_str(example).unwrap();
        let (ours, theirs): (serde_json::Value, serde_json::Value) =
            (serde_json::to_value(&report).unwrap(), serde_json::from_str(example).unwrap());
        assert_eq!(ours, theirs);
    }
    assert_eq!(crash(), serde_json::from_str(EXAMPLES[0]).unwrap());
}

/// However long a fact is, it is cut to what the inbox takes: it would refuse the whole
/// report, and nobody would hear of the fault.
#[test]
fn the_longest_report_is_one_the_inbox_takes() {
    let long = "x".repeat(MOST_WORDS + 1);
    let maker = Maker {
        app: "market",
        version: long.clone(),
        package: long.clone(),
        system: long.clone(),
        processor: long.clone(),
        layout: long.clone(),
    };
    let crash = maker.crash(&long, &long, 7, &long).with_words(&long);
    assert_eq!(crash, serde_json::from_str(EXAMPLES[3]).unwrap());
    let error = Error::from(Told::new(long.clone()));
    let failed = FailedInstall { store: &long, step: &long, error: &error, sentences: std::slice::from_ref(&long) };
    let install = maker.failed_install(&failed).about(&long).with_words(&long);
    assert_eq!(install, serde_json::from_str(EXAMPLES[4]).unwrap());
}

#[test]
fn all_that_is_sent_is_shown() {
    let install =
        FailedInstall { store: "flathub", step: "install", error: &Error::NotFound("Gone.".into()), sentences: &[] };
    for report in [
        crash().with_words("I pressed\nRemove."),
        maker().failed_install(&install).about("Some Game"),
        maker().problem("It is slow.", true),
    ] {
        let shown: Vec<String> = report.lines().into_iter().map(|(_, said)| said).collect();
        let sent = serde_json::to_value(&report).unwrap();
        for (name, value) in sent.as_object().unwrap().iter().filter(|(name, _)| *name != "form") {
            assert!(shown.iter().any(|said| said == value.as_str().unwrap()), "{name} is sent and not shown");
        }
        assert_eq!(shown.len(), sent.as_object().unwrap().len() - 1);
    }
}

#[test]
fn nothing_of_the_person_s_is_left_in_an_error() {
    let names = ["ann", "Some Game", "org.example.Game"];
    for (said, left) in [
        (
            r#"called `Result::unwrap()` on an `Err` value: Os { code: 2, kind: NotFound, message: "No such file" }"#,
            "called `Result::unwrap()` on an `Err` value: Os { code: 2, kind: NotFound, message: <text> }",
        ),
        (
            "end byte index 3 is not a char boundary; it is inside 'é' (bytes 2..4) of `café near me`",
            "end byte index 3 is not a char boundary; it is inside <text> (bytes 2..4) of <text>",
        ),
        // A quote inside what is quoted, and one that is never closed.
        (r#"no app "a \"private\" search" here"#, "no app <text> here"),
        ("searched for `my `secret` words", "searched for <text>secret<text>"),
        ("no entry \"my secret words", "no entry <text>"),
        ("couldn't open /home/ann/My Games/Some Game.exe: No space left", "couldn't open <file>: No space left"),
        (r"cannot read C:\Users\Ann\secret plans.txt", "cannot read <file>"),
        ("read ~/diary.txt", "read <file>"),
        ("https://example.com/a?token=abc answered", "<address> answered"),
        ("ann@example.com was refused", "<address> was refused"),
        ("private-site.example answered with error 404.", "<address> answered with error 404."),
        ("api.github.com answered with error 404.", "api.github.com answered with error 404."),
        ("10.0.0.12 and fe80::1ff:fe23:4567:890a", "<address> and <address>"),
        ("bad key ghp_0123456789abcdefABCDEF0123", "bad key <key>"),
        ("Some Game could not be installed for Ann", "<name> could not be installed for <name>"),
        ("SOME GAME SOME GAME", "<name> <name>"),
        ("org.example.Game is not there", "<name> is not there"),
        // What is nobody's stays.
        (
            "index out of bounds: the len is 3 but the index is 7",
            "index out of bounds: the len is 3 but the index is 7",
        ),
        ("annual cannon", "annual cannon"),
        ("cannot use std::sync::Mutex", "cannot use std::sync::Mutex"),
        ("either and/or both at 12:30", "either and/or both at 12:30"),
    ] {
        assert_eq!(clean_of(said, &names), left, "{said}");
    }
}

#[test]
fn a_place_in_the_code_has_no_folder_of_whoever_built_it() {
    for (file, left) in [
        ("crates/app/src/library.rs", "crates/app/src/library.rs:7"),
        (r"crates\app\src\library.rs", "crates/app/src/library.rs:7"),
        (
            "/home/ann/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/slint-1.19.0/src/a.rs",
            "slint-1.19.0/src/a.rs:7",
        ),
        (
            r"C:\Users\Ann\.cargo\git\checkouts\crumpet-fetch-0123456789abcdef\0123456\crates\fetch\src\a.rs",
            "crumpet-fetch/crates/fetch/src/a.rs:7",
        ),
        ("/rustc/0123456789abcdef/library/core/src/option.rs", "library/core/src/option.rs:7"),
        ("/home/ann/secret/crates/fetch/src/a.rs", "crates/fetch/src/a.rs:7"),
        ("/home/ann/secret/a.rs", "a.rs:7"),
        ("../ann/a.rs", "a.rs:7"),
    ] {
        assert_eq!(place(file, 7), left);
    }
}

/// Whatever fills an error's sentence may be something the person has: none of it is told.
#[test]
fn a_failed_install_tells_the_sentence_and_nothing_that_fills_it() {
    let sentences = [
        "{} could not be installed.",
        "{} did not arrive as GOG says it should be. It was removed; try again.",
        "{} did not arrive{}",
        "{} would replace {}, so nothing was replaced. Remove {} first if you want {}.",
        "{} answered with error {}.",
        "{}: {}",
        "{}",
        "The file is empty.",
    ]
    .map(str::to_string);
    for (error, left) in [
        (
            Told::new("{name} could not be installed.").detail("not found: some-game").into(),
            "… could not be installed. (Told)",
        ),
        (
            Error::Unsupported(
                "setup_some_game_1.2.exe did not arrive as GOG says it should be. It was removed; try again.".into(),
            ),
            "… did not arrive as GOG says it should be. It was removed; try again. (Unsupported)",
        ),
        (
            Error::Unsupported(
                "lumen-bin would replace lumen, so nothing was replaced. Remove lumen first if you want lumen-bin."
                    .into(),
            ),
            "… would replace …, so nothing was replaced. Remove … first if you want …. (Unsupported)",
        ),
        (
            Error::Status { code: 404, url: "https://example.com/some-game".into() },
            "… answered with error …. (Status 404)",
        ),
        (Told::new("The file is empty.").into(), "The file is empty. (Told)"),
        // One nobody wrote a sentence for: only what kind it is.
        (Error::Unsupported("Some Game: is odd".into()), "Unsupported"),
        (Error::Parse("some-game at line 3".into()), "Parse"),
        (Error::Io(std::io::ErrorKind::NotFound.into()), "Io NotFound"),
    ] {
        let failed = FailedInstall { store: "flathub", step: "install", error: &error, sentences: &sentences };
        let report = maker().failed_install(&failed);
        assert_eq!(report.error, left, "{error:?}");
        assert!(serde_json::to_string(&report.about("Some Game")).unwrap().contains("Some Game"));
    }
}

/// The account this runs as, whatever it is called.
#[test]
fn the_account_s_own_name_is_taken_out() {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap();
    let account = home.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap();
    assert!(account.chars().count() > 1, "{home}");
    assert_eq!(clean(&format!("not for {account} here")), "not for <name> here");
}

#[test]
fn what_is_the_person_s_own_affair_is_no_failure_to_report() {
    let told = |summary: &str, action| Error::from(Told::new(summary).action(action));
    for error in [
        Error::Cancelled,
        Error::Network("No connection.".into()),
        Error::Status { code: 503, url: "https://example.com".into() },
        Error::Io(std::io::ErrorKind::StorageFull.into()),
        told("Nothing was changed: the password wasn't given.", Action::TryAgain),
        told("No internet connection.", Action::TryAgain),
        told("Update your system first.", Action::UpdateSystem),
        Told::new("{name} could not be installed.").detail("error: No space left on device").into(),
        told("Sign in to Ann's Shop first.", Action::None),
    ] {
        assert!(!worth_reporting(&error), "{error:?}");
    }
    for error in [
        Error::Status { code: 404, url: "https://example.com".into() },
        Error::Io(std::io::ErrorKind::NotFound.into()),
        told("The installer stopped.", Action::TryAgain),
    ] {
        assert!(worth_reporting(&error), "{error:?}");
    }
}

#[test]
fn nothing_goes_without_a_yes_unless_always_was_chosen() {
    let reports = reports("choice");
    let put = || write_waiting(&reports.folder, &crash());
    assert_eq!(reports.after_a_crash(Choice::default()), None, "no crash, no question");
    put();
    assert_eq!(reports.after_a_crash(Choice::default()), Some(Next::Ask(crash())));
    // Closed without an answer: the question comes again.
    assert_eq!(reports.after_a_crash(Choice::Ask), Some(Next::Ask(crash())));
    assert_eq!(reports.after_a_crash(Choice::Always), Some(Next::Send(crash())));
    assert_eq!(reports.after_a_crash(Choice::Never), None);
    assert_eq!(reports.after_a_crash(Choice::Ask), None, "a crash before \"Never\" is not kept");
}

#[test]
fn a_choice_this_version_does_not_know_is_to_ask() {
    for choice in [Choice::Ask, Choice::Always, Choice::Never] {
        assert_eq!(serde_json::from_str::<Choice>(&serde_json::to_string(&choice).unwrap()).unwrap(), choice);
    }
    assert_eq!(serde_json::from_str::<Choice>("\"sometimes\"").unwrap(), Choice::Ask);
}

#[test]
fn the_same_fault_is_asked_about_once_in_a_version() {
    let reports = reports("once");
    reports.answered(&crash());
    let again = maker().crash(
        "index out of bounds: the len is 5 but the index is 9",
        "crates/app/src/library.rs",
        214,
        "search",
    );
    write_waiting(&reports.folder, &again);
    assert_eq!(reports.after_a_crash(Choice::Ask), None);
    assert!(!reports.folder.join(WAITING).exists());
    let newer = Maker { version: "0.13.0".into(), ..maker() };
    // (The very same in a newer version: what was to be mended is not.)
    let still =
        newer.crash("index out of bounds: the len is 5 but the index is 9", "crates/app/src/library.rs", 214, "search");
    for other in [still, maker().crash("something else", "a.rs", 1, "")] {
        write_waiting(&reports.folder, &other);
        assert_eq!(reports.after_a_crash(Choice::Ask), Some(Next::Ask(other)));
    }
}

#[test]
fn a_report_is_sent_as_it_was_shown_and_can_be_deleted() {
    let (reports, inbox) = (reports("sent"), Inbox::that_says(TAKEN));
    write_waiting(&reports.folder, &crash());
    reports.send(&inbox, &crash(), true).unwrap();
    reports.send(&inbox, &maker().problem("It is slow.", false), true).unwrap();
    let (url, body) = inbox.was_sent()[0].clone();
    assert_eq!(url, "https://reports.example/v1/report");
    assert_eq!(body["report"], serde_json::to_value(crash()).unwrap());
    assert_eq!(body.as_object().unwrap().len(), 2, "the number and the report, nothing else");
    assert_eq!(reports.after_a_crash(Choice::Ask), None, "sent is answered");

    let sent = reports.sent();
    assert!(sent.len() == 2 && sent.iter().all(|sent| sent.arrived));
    let keys: Vec<&str> = sent.iter().map(Sent::key).collect();
    assert!(keys[0] != keys[1] && keys.iter().all(|key| key.len() == 64), "{keys:?}");
    reports.delete(&inbox, keys[0]).unwrap();
    let (url, body) = inbox.was_sent().pop().unwrap();
    assert_eq!((url.as_str(), body["key"].as_str()), ("https://reports.example/v1/delete", Some(keys[0])));
    assert_eq!(reports.sent(), [sent[1].clone()]);
}

#[test]
fn a_report_that_did_not_arrive_is_sent_again_under_the_same_number() {
    for trouble in ["", r#"{"ok":false,"later":true}"#, "<html>Sign in to this Wi-Fi</html>"] {
        let (reports, away) = (reports("again"), Inbox::that_says(trouble));
        assert!(reports.send(&away, &crash(), true).is_err());
        assert!(!reports.sent()[0].arrived);
        let back = Inbox::that_says(TAKEN);
        // (Whatever was chosen for those nobody is asked about: this one had its yes.)
        assert!(reports.unfinished(Choice::Never));
        reports.finish(&back, Choice::Never);
        reports.finish(&back, Choice::Never);
        assert_eq!(back.was_sent().len(), 1, "once it is there it is not sent again");
        assert_eq!(back.was_sent()[0], away.was_sent()[0]);
        assert!(reports.sent()[0].arrived);
    }
    let (reports, refuses) = (reports("refused"), Inbox::that_says(r#"{"ok":false,"why":"unknown form"}"#));
    assert!(reports.send(&refuses, &crash(), true).is_err());
    assert_eq!(reports.sent(), [], "one the inbox will never take is not kept");
}

#[test]
fn a_report_deleted_without_a_connection_is_never_sent_again() {
    let (reports, away, back) = (reports("deleted"), Inbox::that_says(""), Inbox::that_says(TAKEN));
    assert!(reports.send(&away, &crash(), true).is_err());
    let key = reports.sent()[0].key().to_string();
    assert!(reports.delete(&away, &key).is_err());
    assert!(reports.sent()[0].deleted, "one that may be in the inbox stays on the list");
    assert!(reports.unfinished(Choice::Never));
    reports.finish(&back, Choice::Always);
    let asked: Vec<String> = back.was_sent().into_iter().map(|(url, _)| url).collect();
    assert_eq!(asked, ["https://reports.example/v1/delete"]);
    assert_eq!(reports.sent(), []);
    assert!(!reports.unfinished(Choice::Always));
}

/// Deleted while another was on its way: the list that was read before is out of date.
#[test]
fn a_report_deleted_while_others_are_sent_is_not_sent() {
    struct Deletes<'a>(&'a Reports, Mutex<Vec<String>>);
    impl Http for Deletes<'_> {
        fn get(&self, _: &str) -> Result<String> {
            panic!("a report asks for nothing")
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            panic!("a report downloads nothing")
        }
        fn submit_json(&self, _: &str, body: &str) -> Result<String> {
            let body: serde_json::Value = serde_json::from_str(body).unwrap();
            self.1.lock().unwrap().push(body["key"].as_str().unwrap().to_string());
            // The person deletes every other one just now.
            let key = body["key"].as_str().unwrap();
            self.0
                .change_sent(|all| all.iter_mut().filter(|one| one.key != key).for_each(|one| one.deleted = true))
                .unwrap();
            Ok(TAKEN.to_string())
        }
    }
    let (reports, away) = (reports("meanwhile"), Inbox::that_says(""));
    let _ = reports.send(&away, &crash(), true);
    let _ = reports.send(&away, &maker().problem("It is slow.", false), true);
    let inbox = Deletes(&reports, Mutex::default());
    reports.finish(&inbox, Choice::Ask);
    assert_eq!(inbox.1.lock().unwrap().len(), 1);
}

/// Deleted while it is on its way: the deletion waits until it is there, or it would arrive
/// after it, with nobody left who knows its number.
#[test]
fn a_deletion_waits_for_a_report_that_is_on_its_way() {
    struct Slow(Mutex<Vec<String>>, std::sync::mpsc::Sender<()>);
    impl Http for Slow {
        fn get(&self, _: &str) -> Result<String> {
            panic!("a report asks for nothing")
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            panic!("a report downloads nothing")
        }
        fn submit_json(&self, url: &str, _: &str) -> Result<String> {
            if url.ends_with("/report") {
                self.1.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            self.0.lock().unwrap().push(url.rsplit('/').next().unwrap().to_string());
            Ok(TAKEN.to_string())
        }
    }
    let reports = reports("on-its-way");
    let (began, begins) = std::sync::mpsc::channel();
    let inbox = Slow(Mutex::default(), began);
    std::thread::scope(|scope| {
        scope.spawn(|| reports.send(&inbox, &crash(), true).unwrap());
        begins.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        reports.delete(&inbox, reports.sent()[0].key()).unwrap();
    });
    assert_eq!(*inbox.0.lock().unwrap(), ["report", "delete"]);
    assert_eq!(reports.sent(), []);
}

/// An inbox that takes no more today still deletes.
#[test]
fn deletions_do_not_wait_behind_what_cannot_be_sent() {
    struct Full(Mutex<Vec<String>>);
    impl Http for Full {
        fn get(&self, _: &str) -> Result<String> {
            panic!("a report asks for nothing")
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            panic!("a report downloads nothing")
        }
        fn submit_json(&self, url: &str, _: &str) -> Result<String> {
            self.0.lock().unwrap().push(url.rsplit('/').next().unwrap().to_string());
            Ok(if url.ends_with("/delete") { TAKEN } else { r#"{"ok":false,"later":true}"# }.to_string())
        }
    }
    let reports = reports("full");
    let sent = |key: &str, ago: u64, deleted: bool| Sent {
        key: key.to_string(),
        at: now_unix() - ago,
        report: crash(),
        arrived: false,
        agreed: true,
        deleted,
    };
    reports.write(SENT, &vec![sent("new", 1, false), sent("old", 9, true)]).unwrap();
    let inbox = Full(Mutex::default());
    reports.finish(&inbox, Choice::Ask);
    assert_eq!(*inbox.0.lock().unwrap(), ["delete", "report"]);
    assert_eq!(reports.sent().iter().map(Sent::key).collect::<Vec<_>>(), ["new"]);
}

#[test]
fn what_went_without_asking_is_not_sent_later_once_the_person_is_to_be_asked() {
    for (choice, goes) in [(Choice::Ask, false), (Choice::Never, false), (Choice::Always, true)] {
        let (reports, back) = (reports("unasked"), Inbox::that_says(TAKEN));
        assert!(reports.send(&Inbox::that_says(""), &crash(), false).is_err());
        assert_eq!(reports.sent()[0].goes_again(choice), goes);
        assert_eq!(reports.unfinished(choice), goes);
        reports.finish(&back, choice);
        assert_eq!(back.was_sent().len(), usize::from(goes), "{choice:?}");
    }
}

#[test]
fn what_the_inbox_no_longer_has_is_no_longer_listed() {
    let reports = reports("old");
    let sent = |days: u64| Sent {
        key: days.to_string(),
        at: now_unix() - days * 24 * 60 * 60,
        report: crash(),
        arrived: true,
        agreed: true,
        deleted: false,
    };
    reports.write(SENT, &vec![sent(KEPT_DAYS + 2), sent(KEPT_DAYS), sent(1)]).unwrap();
    let keys: Vec<String> = reports.sent().iter().map(|sent| sent.key.clone()).collect();
    assert_eq!(keys, ["1", "90"]);
    // Nor kept in the file, from the next start on.
    reports.after_a_crash(Choice::Ask);
    assert_eq!(reports.read::<Vec<Sent>>(SENT).len(), 2);
}

#[test]
fn without_an_inbox_there_are_no_reports() {
    for address in ["", " ", "http://reports.example", "reports.example"] {
        assert!(Reports::new(&folder("none"), address).is_none(), "{address}");
    }
}

#[test]
fn words_are_sent_as_written_but_for_what_cannot_be_seen() {
    let words = |text: &str| maker().problem(text, false).words;
    assert_eq!(words("  One.\r\nTwo.\u{1b}[2J\u{202e}\n\n"), "One.\nTwo.[2J");
    assert_eq!(words(&"é".repeat(5000)).chars().count(), MOST_WORDS);
    let bare = serde_json::to_value(maker().problem("It is slow.", false)).unwrap();
    assert_eq!(bare, serde_json::json!({ "form": 1, "kind": "problem", "app": "market", "words": "It is slow." }));
    // What is longer than the inbox takes is cut before it is shown.
    let long = maker().crash(&"word ".repeat(300), "a.rs", 1, "");
    assert_eq!(long.error.chars().count(), 500);
}

/// A crash as it really is: this test's own program, run again to stop with a panic.
#[test]
fn a_program_that_stops_writes_down_why() {
    if let Ok(folder) = std::env::var("CRUMPET_TEST_CRASH") {
        watch(Path::new(&folder), maker());
        now_on("library", "tv");
        // Another thread's panic is not the program's end, and is not written down.
        let _ = std::thread::spawn(|| panic!("not this one")).join();
        assert!(!Path::new(&folder).join(WAITING).exists());
        struct Trips;
        impl Drop for Trips {
            fn drop(&mut self) {
                let _ = std::panic::catch_unwind(|| panic!("nor what comes after"));
            }
        }
        let _trips = Trips;
        panic!("no app called {:?}", "a private search");
    }
    let folder = folder("crash");
    let ran = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "troubles::tests::a_program_that_stops_writes_down_why"])
        .env("CRUMPET_TEST_CRASH", &folder)
        .output()
        .unwrap();
    assert!(!ran.status.success());
    let Some(Next::Ask(report)) = Reports::new(&folder, "https://reports.example").unwrap().after_a_crash(Choice::Ask)
    else {
        panic!("{}", String::from_utf8_lossy(&ran.stdout));
    };
    assert_eq!((report.error.as_str(), report.page.as_str()), ("no app called <text>", "library"));
    assert_eq!(report.layout, "tv");
    assert!(report.place.starts_with("crates/fetch/src/troubles/tests.rs:"), "{}", report.place);
}
