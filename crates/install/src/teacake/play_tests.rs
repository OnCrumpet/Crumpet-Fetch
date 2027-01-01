use super::play::{get_within, here_with, kept_from_play, microg_with, set_up_with, MicroG, With};
use super::tests::*;
use super::*;
use crumpet_fetch::teacake::PlayHere;
use std::time::Duration;

const ID: &str = "play:org.example.mines";

fn state(trial: &Trial, state: &str, problem: &str) {
    trial.says("play.state", &format!(r#"{{"state":"{state}","problem":{problem},"running":false}}"#));
}

fn newer() -> Option<Release> {
    Some(Release { version: "0.2.0", url: "https://example.org/teacake.tar.gz", sha256: "" })
}

fn sets_up(trial: &Trial, with: With) -> Result<bool> {
    set_up_with(&Nothing, &trial.dirs, Place { home: None, apart: true }, with, None, &mut |_, _| true)
}

fn gets(trial: &Trial, wait: u64) -> Result<Option<PathBuf>> {
    let app = ForApp { id: ID, here: None };
    let (wait, every) = (Duration::from_millis(wait), Duration::from_millis(20));
    get_within(&trial.dirs, Some(app), PACKAGE, wait, every, &mut |_, _| true)
}

#[test]
fn what_teacake_says_of_google_play_is_understood() {
    let trial = Trial::new("play-state");
    let here = |said: &str, problem: &str| {
        state(&trial, said, problem);
        here_with(&trial.dirs, None, true)
    };
    assert_eq!(here("ready", "null"), PlayHere::Ready);
    assert_eq!(here("no_droidloom", "null"), PlayHere::CanBeSetUp);
    assert_eq!(here("not_added", "null"), PlayHere::CanBeSetUp);
    assert_eq!(here("microg", "null"), PlayHere::HasMicroG);
    assert_eq!(here("needs_new_storage", "null"), PlayHere::AndroidInUse);
    assert_eq!(here("no_droidloom", "\"processor\""), PlayHere::WrongProcessor);
    assert_eq!(here("ready", "\"no_wayland\""), PlayHere::NoWayland, "there, and cannot open");
    assert_eq!(here("ready", "\"something_new\""), PlayHere::Unknown, "no promise");
}

/// An older Teacake ends with a usage error, and nothing is offered then.
#[test]
fn a_teacake_that_cannot_tell_offers_nothing() {
    let trial = Trial::new("play-old");
    assert_eq!(here_with(&trial.dirs, newer(), true), PlayHere::Unknown, "the system's own, which stays");
    std::fs::remove_file(trial.root.join("bin/teacake")).unwrap();
    assert_eq!(here_with(&trial.dirs, None, true), PlayHere::Unknown, "none to fetch");
    let old = Release { version: "0.1.2", ..newer().unwrap() };
    assert_eq!(here_with(&trial.dirs, Some(old), true), PlayHere::Unknown, "the one to fetch cannot either");
    assert_eq!(here_with(&trial.dirs, newer(), true), PlayHere::CanBeSetUp);
    assert_eq!(here_with(&trial.dirs, newer(), false), PlayHere::NoWayland);
}

#[test]
fn an_app_from_google_play_is_kept_once_it_has_come() {
    let trial = Trial::new("play-comes");
    state(&trial, "ready", "null");
    trial.says("installs-at-once", "");
    let run = gets(&trial, 5_000).unwrap().unwrap();
    assert!(std::fs::read_to_string(&run).unwrap().contains("launch org.example.mines --engine droidloom"));
    assert_eq!(folder_of(&trial.dirs, &run).as_deref(), run.parent());
    assert_eq!(Engine::of(run.parent().unwrap()), Engine::Droidloom, "removed there too");
    // Without starting Android to look.
    assert!(trial.asked_whole().iter().all(|line| !line.ends_with(" list")));
    assert!(kept_from_play(&trial.dirs).is_empty(), "given once");
}

/// A large one, or a person who takes their time: nothing waits for ever, and it is found.
#[test]
fn one_that_comes_later_is_found_later() {
    let trial = Trial::new("play-later");
    state(&trial, "ready", "null");
    assert_eq!(gets(&trial, 50).unwrap(), None);
    assert!(kept_from_play(&trial.dirs).is_empty(), "not there yet");
    std::fs::create_dir_all(trial.root.join("droidloom")).unwrap();
    trial.says("droidloom/org.example.mines", "");
    trial.says("droidloom/org.example.other", "");
    let came = kept_from_play(&trial.dirs);
    assert_eq!(came.iter().map(|came| came.id.as_str()).collect::<Vec<_>>(), [ID], "only what was asked for here");
    assert!(came[0].run.is_file());
    let entry = came[0].entry(7);
    assert_eq!((entry.id.as_str(), entry.name.as_str(), entry.installed_at), (ID, "Mines", 7));
    assert!(entry.store_managed && is_launcher(Path::new(entry.path.as_ref().unwrap())), "opened and removed here");
}

/// Nobody was sent for anything: nothing is started to find that out.
#[test]
fn nothing_is_asked_where_nothing_is_awaited() {
    let trial = Trial::new("play-none");
    state(&trial, "ready", "null");
    assert!(kept_from_play(&trial.dirs).is_empty());
    assert!(trial.asked_whole().is_empty());
}

#[test]
fn google_play_that_does_not_open_says_why() {
    let trial = Trial::new("play-shut");
    state(&trial, "ready", "null");
    trial.fails("google-play", "no_wayland", "needs Wayland");
    let said = gets(&trial, 50).unwrap_err().to_string();
    assert!(said.contains("Google Play did not open"), "{said}");
    assert!(!runner_home(&trial.dirs).join("from-play").join(PACKAGE).exists(), "nothing to wait for");
}

#[test]
fn google_play_is_set_up_only_where_android_can_take_it_in() {
    let trial = Trial::new("play-setup");
    let began = |trial: &Trial| trial.asked_whole().iter().any(|line| line.contains("setup"));
    state(&trial, "needs_new_storage", "null");
    assert!(sets_up(&trial, With::GooglePlay).is_err() && !began(&trial), "what is in Android is never touched");
    state(&trial, "microg", "null");
    assert!(sets_up(&trial, With::GooglePlay).is_err() && !began(&trial));
    state(&trial, "ready", "null");
    assert!(!sets_up(&trial, With::GooglePlay).unwrap() && !began(&trial), "there already");
    state(&trial, "no_droidloom", "null");
    assert!(sets_up(&trial, With::GooglePlay).unwrap(), "a restart is needed");
    assert!(trial.asked_whole().contains(&"--json setup droidloom --with google-play --agreed".to_string()));
}

/// Ended after the password, the system's packages could be left half installed.
#[test]
fn a_setup_is_stopped_only_before_it_begins() {
    let trial = Trial::new("play-stop");
    state(&trial, "no_droidloom", "null");
    let place = Place { home: None, apart: true };
    let mut asked = 0;
    let stopped = set_up_with(&Nothing, &trial.dirs, place, With::GooglePlay, None, &mut |_, _| false);
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert!(!trial.asked_whole().iter().any(|line| line.contains("setup")));
    // Stopped while it is at it: it goes on to its end.
    trial.says("setup.slow", "");
    let root = trial.root.clone();
    let mut going = |_: u64, _: Option<u64>| {
        asked += 1;
        !std::fs::read_to_string(root.join("asked")).unwrap_or_default().contains("setup")
    };
    let done = set_up_with(&Nothing, &trial.dirs, place, With::GooglePlay, None, &mut going);
    assert!(done.unwrap() && asked > 0);
}

#[test]
fn microg_goes_into_the_engine_that_new_apps_go_to() {
    let trial = Trial::new("play-microg");
    state(&trial, "no_droidloom", "null");
    assert!(!sets_up(&trial, With::MicroG).unwrap());
    assert!(trial.asked_whole().contains(&"--json setup apk-starter --with microg".to_string()));
    for program in DROIDLOOMS_PROGRAMS {
        trial.says(&format!("bin/{program}"), "");
    }
    state(&trial, "not_added", "null");
    sets_up(&trial, With::MicroG).unwrap();
    assert!(trial.asked_whole().contains(&"--json setup droidloom --with microg --agreed".to_string()));
}

#[test]
fn microg_is_offered_where_it_can_be_added() {
    let trial = Trial::new("play-microg-here");
    assert_eq!(microg_with(&trial.dirs, None, true), MicroG::NotOffered, "an older Teacake");
    state(&trial, "no_droidloom", "null");
    let has = |services: &str| {
        let engine = format!(r#"{{"id":"{ENGINE}","installed":true,"services":{services}}}"#);
        trial.says("engines.says", &format!(r#"{{"ok":true,"data":[{engine}]}}"#));
        microg_with(&trial.dirs, None, true)
    };
    assert_eq!(has("null"), MicroG::CanBeAdded);
    assert_eq!(has("\"microg\""), MicroG::Here);
    assert_eq!(microg_with(&trial.dirs, None, false), MicroG::NotOffered, "apps are not kept apart here");
    for program in DROIDLOOMS_PROGRAMS {
        trial.says(&format!("bin/{program}"), "");
    }
    for (said, is) in [
        ("not_added", MicroG::CanBeAdded),
        ("microg", MicroG::Here),
        ("ready", MicroG::NotOffered),
        ("needs_new_storage", MicroG::NotOffered),
    ] {
        state(&trial, said, "null");
        assert_eq!(microg_with(&trial.dirs, None, true), is, "{said}");
    }
}
