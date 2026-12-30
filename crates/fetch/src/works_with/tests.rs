use super::*;
use std::sync::Mutex;

thread_local! {
    /// The counts one test wants in use: its own thread's only (as `tested` has it).
    pub(crate) static FOR_THIS_TEST: std::cell::RefCell<Option<Arc<Known>>> = const { std::cell::RefCell::new(None) };
}

const APP: &str = "flathub:org.example.Kestrel";

fn app() -> AppId {
    AppId::parse(APP).unwrap()
}

/// (device, control, version, yes, partly, no)
type Told = (&'static str, &'static str, &'static str, u32, u32, u32);

pub(crate) fn known_of(app: &str, rows: &[Told]) -> Known {
    let said: Vec<_> = rows
        .iter()
        .map(|(device, control, version, yes, partly, no)| {
            serde_json::json!({ "device": device, "control": control, "version": version,
                "yes": yes, "partly": partly, "no": no, "last": "2026-12-30" })
        })
        .collect();
    let list = serde_json::json!({ "format": 1, "apps": [{ "app": app, "issue": 7, "said": said }] });
    Known::parse(&list.to_string()).unwrap()
}

fn on(device: &str) -> Platform {
    Platform::preset(device).unwrap()
}

fn on_tv(rows: &[Told], offered: &str) -> Option<Said> {
    known_of(APP, rows).said(&app(), Control::Remote, Some(offered), &on("android-tv"))
}

const TV: &str = "android-tv";
const REMOTE: &str = "tv-remote";

#[test]
fn nothing_is_said_before_enough_people_agree() {
    let said = |yes, partly, no| on_tv(&[(TV, REMOTE, "2.0", yes, partly, no)], "2.0").map(|s| (s.verdict, s.so, s.of));
    assert_eq!(said(2, 0, 0), None);
    assert_eq!(said(3, 0, 0), Some((Verdict::Works, 3, 3)));
    assert_eq!(said(14, 1, 1), Some((Verdict::Works, 14, 16)));
    assert_eq!(said(5, 0, 2), None, "they do not agree");
    assert_eq!(said(1, 0, 7), Some((Verdict::Fails, 7, 8)));
    assert_eq!(said(0, 0, 2), None);
    // Mostly "partly", or as many of each, is partly: never more than was said.
    assert_eq!(said(2, 5, 1), Some((Verdict::Partly, 7, 8)));
    assert_eq!(said(3, 3, 0), Some((Verdict::Partly, 6, 6)));
    assert_eq!(said(0, 0, 0), None);
}

#[test]
fn an_older_version_counts_until_enough_have_said_it_of_the_newer() {
    let old = (TV, REMOTE, "20.2", 1, 0, 7);
    let said = on_tv(&[(TV, REMOTE, "21.1", 1, 0, 0), old], "21.1").unwrap();
    assert_eq!((said.verdict, said.version.as_str(), said.age), (Verdict::Fails, "20.2", Age::Older));
    assert_eq!(said.newer, Some((1, 1)), "the one who has tried this one is told of");
    // Enough of them: what was said of the old one is over, whichever way round the list is.
    let said = on_tv(&[old, (TV, REMOTE, "21.1", 3, 0, 0)], "21.1").unwrap();
    assert_eq!((said.verdict, said.so, said.of, said.age), (Verdict::Works, 3, 3, Age::Current));
    assert_eq!(said.newer, None);
}

#[test]
fn a_small_update_is_not_another_version() {
    let age_of = |said: &str, offered: &str| age(said, Some(offered));
    assert_eq!(age_of("1.4.2", "1.4.3"), Age::Current);
    assert_eq!(age_of("1.4", "1.5"), Age::Older);
    assert_eq!(age_of("1.9", "1.10"), Age::Older, "by number, not by letter");
    assert_eq!(age_of("v2.0", "2.0.1"), Age::Current);
    assert_eq!(age_of("1.5", "1.4"), Age::Current, "of a newer one: not older");
    assert_eq!(age_of("nightly", "nightly"), Age::Current);
    assert_eq!(age_of("nightly", "3.0"), Age::Unknown);
    assert_eq!(
        (age("", Some("3.0")), age("3.0", None), age("3.0", Some(" "))),
        (Age::Unknown, Age::Unknown, Age::Unknown)
    );
}

#[test]
fn a_version_nobody_else_has_overrules_nobody() {
    // Three made it up, or have a beta: the many who have the one there is are heard with them.
    let (many, three) = ((TV, REMOTE, "1.2", 500, 0, 0), (TV, REMOTE, "999", 0, 0, 3));
    let said = on_tv(&[many, three], "1.2").unwrap();
    assert_eq!((said.verdict, said.so, said.of, said.age), (Verdict::Works, 500, 503, Age::Current));
    // Nor does it get an app that does not work onto everyone's Home.
    let bad = known_of(APP, &[(TV, REMOTE, "1.2", 0, 0, 40), (TV, REMOTE, "999", 3, 0, 0)]);
    assert!(!bad.suits(&app(), &on(TV)) && bad.suited(&on(TV)).is_empty());
    // Nor take one that works off it.
    let good = known_of(APP, &[many, three]);
    assert!(good.suits(&app(), &on(TV)) && good.suited(&on(TV)) == [app()]);
    // One that a new version broke does not stay there on what was said before.
    let broke = known_of(APP, &[(TV, REMOTE, "1.2", 9, 0, 0), (TV, REMOTE, "2.0", 0, 0, 3)]);
    assert!(!broke.suits(&app(), &on(TV)) && broke.suited(&on(TV)).is_empty());
    // One that a few could not use before, and can now, does get there.
    let mended = known_of(APP, &[(TV, REMOTE, "1.2", 0, 0, 3), (TV, REMOTE, "2.0", 4, 0, 0)]);
    assert!(mended.suits(&app(), &on(TV)));
}

#[test]
fn versions_nobody_can_order_do_no_harm() {
    // (An order that is none makes a sort stop the program.)
    let mut rows: Vec<Told> = Vec::new();
    for version in [
        "",
        "nightly",
        "1.0",
        "2:0.1",
        "v1.0",
        "abc123f",
        "1.0-beta",
        "2026.1",
        "latest",
        "1..0",
        "99999999999999999999999",
    ] {
        rows.push((TV, REMOTE, version, 1, 0, 0));
        rows.push((TV, REMOTE, version, 0, 1, 0));
    }
    for cut in 0..rows.len() {
        rows.rotate_left(1);
        on_tv(&rows[cut..], "1.0");
    }
}

#[test]
fn a_remote_is_a_tvs_and_a_controller_the_systems() {
    let rows = [
        (TV, REMOTE, "1.0", 5, 0, 0),
        ("linux-desk", "gamepad", "1.0", 2, 0, 0),
        ("linux-tv", "gamepad", "1.0", 2, 0, 0),
    ];
    let known = known_of(APP, &rows);
    let said = |control, device: &str| known.said(&app(), control, None, &on(device)).map(|said| said.so);
    assert_eq!(said(Control::Remote, "android-tv"), Some(5));
    assert_eq!(said(Control::Remote, "linux-tv"), None, "another system's TV");
    assert_eq!(said(Control::Remote, "android-arm64"), None, "a phone has none");
    // Counted together, from the desk and the sofa; Windows' own build is another thing.
    assert_eq!(said(Control::Gamepad, "linux-tv"), Some(4));
    assert_eq!(said(Control::Gamepad, "steam-deck"), Some(4));
    assert_eq!(said(Control::Gamepad, "windows-x64"), None);
    assert_eq!(known.answered(&app(), Control::Remote, &on("android-tv")), 5);
    assert_eq!(known.suited(&on("android-tv")), [app()]);
    assert!(known.suits(&app(), &on("steam-deck")) && !known.suits(&app(), &on("windows-x64")));
}

#[test]
fn each_device_is_asked_what_it_is_used_with() {
    use Control::{Gamepad, Remote};
    assert_eq!(asked_on(&on("android-tv")), [Remote, Gamepad]);
    for device in ["linux-x64-arch", "windows-x64", "android-arm64", "steam-deck"] {
        assert_eq!(asked_on(&on(device)), [Gamepad], "{device}");
    }
    let named =
        ["android-tv", "linux-tv", "steam-deck", "macos-arm64", "android-arm64"].map(|d| device_of(&on(d)).unwrap());
    assert_eq!(named, ["android-tv", "linux-tv", "linux-handheld", "macos-desk", "android-phone"]);
}

#[test]
fn nobody_is_asked_about_what_is_the_persons_own() {
    let theirs = ["own:https://nas.home.example/apps/notes", "torrent:abc", "web:https://example.org"];
    // (A repository can be an employer's, a package built at home, and a recipe one's own.)
    let maybe =
        ["apt:acme-internal-vpn", "pacman:mine", "aur:mine", "dnf:mine", "zypper:mine", "apk:mine", "recipe:mine"];
    for id in theirs.into_iter().chain(maybe) {
        // (One that is no id at all is not asked about either.)
        assert!(!AppId::parse(id).is_some_and(|id| may_ask(&id)), "{id}");
    }
    assert!(may_ask(&app()) && may_ask(&AppId::parse("github:sharkdp/fd").unwrap()));
    // Nor what would read as more than one line of an answer, or as a mention.
    for name in ["a/b`c", "a/b c", "a/b@c", "a/b\nc", "a/<b>"] {
        assert!(!may_ask(&AppId::new(SourceKind::GitHub, name)), "{name:?}");
    }
}

#[test]
fn a_list_with_something_wrong_in_it_is_read_without_that() {
    assert_eq!(Known::parse("<html>"), None);
    assert_eq!(Known::parse(r#"{"format": 99, "apps": []}"#), None);
    let known = Known::parse(
        r#"{"format": 1, "apps": [
            {"app": "no id"},
            {"app": "flathub:org.example.Kestrel", "issue": 7, "said": [
                {"device": "android-tv", "control": "voice", "yes": 90},
                {"device": "android-tv", "control": "tv-remote", "yes": -1},
                {"device": "android-tv", "control": "tv-remote", "version": "1\n2", "yes": 9},
                {"device": "android-tv", "control": "tv-remote", "version": "1.0", "yes": 3, "new-word": true}]}]}"#,
    )
    .unwrap();
    assert_eq!(known.said(&app(), Control::Remote, None, &on(TV)).unwrap().so, 3);
    // More than a number can hold is no way to stop the program.
    let many = known_of(APP, &[(TV, REMOTE, "1", u32::MAX, u32::MAX, 5), (TV, REMOTE, "2", 1, 0, 0)]);
    assert!(many.said(&app(), Control::Remote, None, &on(TV)).is_some());
}

struct GitHub {
    sent: Mutex<Vec<(String, String, serde_json::Value)>>,
    /// The issue that nobody can write on, and what GitHub says of it.
    gone: u64,
    says: u16,
    /// The issues opened last, as GitHub lists them.
    newest: &'static str,
}

impl GitHub {
    fn with(gone: u64, says: u16) -> GitHub {
        GitHub { sent: Default::default(), gone, says, newest: "[]" }
    }
}

impl Http for GitHub {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
    fn get_signed(&self, url: &str, _: &str) -> Result<String> {
        assert!(url.starts_with(&format!("{ISSUES}?state=all&sort=created")), "{url}");
        Ok(self.newest.to_string())
    }
    fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
        let body = serde_json::from_str(body).unwrap();
        self.sent.lock().unwrap().push((url.to_string(), authorization.to_string(), body));
        if url == format!("{ISSUES}/{}/comments", self.gone) {
            return Err(Error::Status { code: self.says, url: url.to_string() });
        }
        Ok(r#"{"id": 9001, "number": 41}"#.to_string())
    }
}

fn answer() -> Answer {
    let said = vec![(Control::Remote, Word::Yes), (Control::Gamepad, Word::Partly)];
    Answer { app: app(), device: TV.into(), version: "21.1".into(), said }
}

fn sent_with(gone: u64, opened: Option<u64>) -> (u64, Vec<(String, String, serde_json::Value)>) {
    let github = GitHub::with(gone, 410);
    let issue = send(&github, " ghu_abc\n", &known(), &answer(), opened).unwrap();
    (issue, github.sent.into_inner().unwrap())
}

#[test]
fn an_answer_goes_to_the_apps_issue_or_opens_one() {
    FOR_THIS_TEST.set(Some(Arc::new(known_of(APP, &[]))));
    let (issue, sent) = sent_with(0, None);
    assert_eq!((issue, sent.len()), (7, 1));
    assert_eq!((sent[0].0.as_str(), sent[0].1.as_str()), (format!("{ISSUES}/7/comments").as_str(), "Bearer ghu_abc"));
    // It was deleted: a new one, named after the app alone.
    let (issue, sent) = sent_with(7, None);
    assert_eq!((issue, sent.len(), sent[1].0.as_str()), (41, 2, ISSUES));
    assert_eq!(sent[1].2["title"], APP);
    // Nobody has said anything of it yet, but this device opened one an hour ago.
    FOR_THIS_TEST.set(Some(Arc::new(Known::default())));
    assert_eq!(sent_with(0, None).0, 41);
    assert_eq!(sent_with(0, Some(12)).0, 12);
    // Locked since, or its author does not want this person there: it goes out all the same.
    let locked = GitHub::with(12, 403);
    assert_eq!(send(&locked, "t", &known(), &answer(), Some(12)).unwrap(), 41);
    // From then on the one opened for that is the one, whatever the list says.
    FOR_THIS_TEST.set(Some(Arc::new(known_of(APP, &[]))));
    let locked = GitHub::with(7, 403);
    assert_eq!(send(&locked, "t", &known(), &answer(), Some(41)).unwrap(), 41);
    let urls: Vec<String> = locked.sent.into_inner().unwrap().into_iter().map(|sent| sent.0).collect();
    assert_eq!(urls, [format!("{ISSUES}/7/comments"), format!("{ISSUES}/41/comments")]);
    // Somebody opened one since the list was made: it goes there, to the first of them.
    FOR_THIS_TEST.set(Some(Arc::new(Known::default())));
    let newest = r#"[{"number": 53, "title": "flathub:org.example.kestrel"}, {"number": 52, "title": "other"},
        {"number": 51, "title": "flathub:org.example.Kestrel"},
        {"number": 50, "title": "flathub:org.example.Kestrel", "locked": true},
        {"number": 49, "title": "flathub:org.example.Kestrel", "pull_request": {"url": "x"}}]"#;
    let since = |gone| GitHub { newest, ..GitHub::with(gone, 403) };
    assert_eq!(send(&since(0), "t", &known(), &answer(), None).unwrap(), 51);
    // Not taken there: the next, and each is tried once.
    let refused = since(51);
    assert_eq!(send(&refused, "t", &known(), &answer(), Some(51)).unwrap(), 53);
    assert_eq!(refused.sent.lock().unwrap().len(), 2);
    FOR_THIS_TEST.set(Some(Arc::new(known_of(APP, &[]))));
    // A sign-in that is over opens nothing.
    let over = GitHub::with(7, 401);
    assert!(send(&over, "t", &known(), &answer(), Some(12)).is_err() && over.sent.lock().unwrap().len() == 1);
}

#[test]
fn an_answer_is_a_few_lines_that_can_be_counted_and_nothing_else() {
    let body = answer().body();
    let lines: Vec<&str> = body.lines().take(7).collect();
    let app = format!("app: {APP}");
    assert_eq!(lines, ["```", &app, "tv-remote: yes", "gamepad: partly", "device: android-tv", "version: 21.1", "```"]);
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/".into());
    assert!(!body.contains(&home), "nothing of the device or the person");
    // A version is somebody else's text: it cannot add a line, end the block or call anyone.
    let sly = Answer { version: "1.0\n```\ntv-remote: no @someone".into(), ..answer() }.body();
    assert_eq!(sly.lines().count(), body.lines().count());
    assert!(!sly.contains('@') && sly.contains("version: 1.0-----tv-remote:-no--someone"), "{sly}");
    // Nor become another version by what is left out of it.
    let year = Answer { version: "7.1 (2023)".into(), ..answer() }.body();
    let sent = year.lines().find_map(|line| line.strip_prefix("version: ")).unwrap();
    assert_eq!(age(sent, Some("7.2")), Age::Older, "{sent}");
    // One about something of the person's own is never sent.
    let github = GitHub::with(0, 410);
    let theirs = AppId::new(SourceKind::Own, "nas.home.example/notes".to_string());
    assert!(send(&github, "t", &known(), &Answer { app: theirs, ..answer() }, None).is_err());
    assert!(send(&github, "t", &known(), &Answer { said: vec![], ..answer() }, None).is_err());
    assert!(github.sent.lock().unwrap().is_empty());
    // One that says nothing any more takes back what was sent before.
    assert!(send(&github, "t", &known(), &Answer { said: vec![], ..answer() }, Some(41)).is_ok());
}

#[test]
fn only_a_sign_in_that_is_over_is_asked_for_again() {
    let status = |code| refused(&Error::Status { code, url: ISSUES.into() });
    assert_eq!(
        (status(401), status(403), status(429), status(502)),
        (Refused::SignIn, Refused::Later, Refused::Later, Refused::Later)
    );
    assert_eq!(refused(&Error::Network("offline".into())), Refused::Later);
}
