use super::super::tests::*;
use super::super::*;
use super::{games_here, get_within, here_with, kept_from_play, knows_play, microg_with, set_up_with, MicroG, With};
use crumpet_fetch::library::Library;
use crumpet_fetch::teacake::PlayHere;
use std::time::Duration;

const PLAY: With = With::GooglePlay { start_over: false };
const ID: &str = "play:org.example.mines";

fn state(trial: &Trial, state: &str, problem: &str) {
    trial.says("play.state", &format!(r#"{{"state":"{state}","problem":{problem},"running":false}}"#));
}

fn has_apps(trial: &Trial, state: &str) {
    trial.says("play.state", &format!(r#"{{"state":"{state}","problem":null,"running":false,"start_over":true}}"#));
}

fn newer() -> Option<Release> {
    Some(Release { version: "0.1.4", url: "https://example.org/teacake.tar.gz", sha256: "" })
}

fn sets_up(trial: &Trial, with: With) -> Result<bool> {
    set_up_with(&Nothing, &trial.dirs, Place { home: None, apart: true }, with, None, &mut |_, _| true)
}

fn gets(trial: &Trial, wait: u64) -> Result<Option<PathBuf>> {
    let app = ForApp { id: ID, here: None };
    let (wait, every) = (Duration::from_millis(wait), Duration::from_millis(20));
    get_within(&trial.dirs, Some(app), PACKAGE, wait, every, &mut |_, _| true)
}

/// The Teacake that is fetched is one that knows of Google Play: with an older one pinned,
/// Google Play would quietly not be offered.
#[test]
fn the_teacake_that_is_fetched_knows_of_google_play() {
    assert!(knows_play(crumpet_fetch::teacake::release(crumpet_fetch::platform::Arch::X86_64)));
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
    assert_eq!(here("microg", "null"), PlayHere::CanBeSetUp, "in its place");
    assert_eq!(here("needs_new_storage", "null"), PlayHere::CanBeSetUp, "nothing is in that Android");
    has_apps(&trial, "needs_new_storage");
    assert_eq!(here_with(&trial.dirs, None, true), PlayHere::StartsOver);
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
    let old = Release { version: "0.1.3", ..newer().unwrap() };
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
    let mut library = Library::default();
    let came = kept_from_play(&trial.dirs, &library);
    assert_eq!(came.len(), 1, "until the library has it: it may not have been saved");
    assert!(gets(&trial, 50).is_ok(), "nor is it taken for another source's");
    library.record_install(came[0].entry(1));
    assert!(kept_from_play(&trial.dirs, &library).is_empty());
}

/// A large one, or a person who takes their time: nothing waits for ever, and it is found.
#[test]
fn one_that_comes_later_is_found_later() {
    let trial = Trial::new("play-later");
    let mut library = Library::default();
    state(&trial, "ready", "null");
    assert_eq!(gets(&trial, 50).unwrap(), None);
    assert!(kept_from_play(&trial.dirs, &library).is_empty(), "not there yet");
    std::fs::create_dir_all(trial.root.join("droidloom")).unwrap();
    trial.says("droidloom/org.example.mines", "");
    trial.says("droidloom/org.example.other", "");
    let came = kept_from_play(&trial.dirs, &library);
    assert_eq!(came.iter().map(|came| came.id.as_str()).collect::<Vec<_>>(), [ID], "only what was asked for here");
    assert!(came[0].run.is_file());
    let entry = came[0].entry(7);
    assert_eq!((entry.id.as_str(), entry.name.as_str(), entry.installed_at), (ID, "Mines", 7));
    assert!(entry.store_managed && is_launcher(Path::new(entry.path.as_ref().unwrap())), "opened and removed here");
    library.record_install(entry);
}

/// Another is waited for when it lands: it is found all the same.
#[test]
fn one_that_comes_while_another_is_awaited_is_not_lost() {
    let trial = Trial::new("play-two");
    state(&trial, "ready", "null");
    assert_eq!(gets(&trial, 50).unwrap(), None);
    std::fs::create_dir_all(trial.root.join("droidloom")).unwrap();
    for package in [PACKAGE, "org.example.other"] {
        trial.says(&format!("droidloom/{package}"), "");
    }
    let app = ForApp { id: "play:org.example.other", here: None };
    let (wait, every) = (Duration::from_secs(5), Duration::from_millis(20));
    let other = get_within(&trial.dirs, Some(app), "org.example.other", wait, every, &mut |_, _| true);
    assert!(other.unwrap().unwrap().ends_with("org.example.other/run"));
    let came = kept_from_play(&trial.dirs, &Library::default());
    assert!(came.iter().any(|came| came.id == ID));
}

/// The same app from F-Droid is not passed off as the one from Google Play.
#[test]
fn an_app_that_is_here_from_elsewhere_is_removed_first() {
    let trial = Trial::new("play-twice");
    state(&trial, "ready", "null");
    trial.says("installs-at-once", "");
    std::fs::create_dir_all(trial.folder()).unwrap();
    std::fs::write(trial.folder().join(RUN), "").unwrap();
    let said = gets(&trial, 50).unwrap_err().to_string();
    assert!(said.contains("another version of this app"), "{said}");
    // Nor where the library has the one from Google Play, as it came from another device.
    let mut entry = crumpet_fetch::library::InstalledApp { id: ID.into(), ..Default::default() };
    let asked = |entry: &crumpet_fetch::library::InstalledApp| {
        not_from_elsewhere(&trial.dirs, Some(ForApp { id: ID, here: Some(entry) }), PACKAGE)
    };
    assert!(asked(&entry).is_err());
    // (That one is an Android app to the catalog too, and not one made for Linux.)
    let library = Library { library: vec![entry.clone()], ..Default::default() };
    let known = here(&trial.dirs, &library);
    assert_eq!(known.iter().map(|app| (app.id.as_str(), app.package.as_str())).collect::<Vec<_>>(), [(ID, "")]);
    entry.path = Some(trial.folder().join(RUN).display().to_string());
    assert!(asked(&entry).is_ok(), "installed again over itself");
    assert!(trial.asked_whole().is_empty(), "Google Play was not opened");
}

/// Two of the system's installers at once could break it.
#[test]
fn only_one_crumpet_app_sets_up_at_a_time() {
    let trial = Trial::new("play-turn");
    state(&trial, "no_droidloom", "null");
    std::fs::create_dir_all(runner_home(&trial.dirs)).unwrap();
    let turn = crumpet_fetch::turn::Turn::now(&runner_home(&trial.dirs).join("set-up"));
    assert!(sets_up(&trial, PLAY).unwrap_err().to_string().contains("could not be set up"));
    assert!(!trial.asked_whole().iter().any(|line| line.contains("setup")));
    drop(turn);
    assert!(sets_up(&trial, PLAY).is_ok());
}

/// Nobody was sent for anything: nothing is started to find that out.
#[test]
fn nothing_is_asked_where_nothing_is_awaited() {
    let trial = Trial::new("play-none");
    let library = Library::default();
    state(&trial, "ready", "null");
    assert!(kept_from_play(&trial.dirs, &library).is_empty());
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
    for is in ["needs_new_storage", "microg"] {
        has_apps(&trial, is);
        assert!(sets_up(&trial, PLAY).is_err() && !began(&trial), "nobody said that Android may be emptied");
    }
    let agreed = With::GooglePlay { start_over: true };
    sets_up(&trial, agreed).unwrap();
    assert!(trial
        .asked_whole()
        .contains(&"--json setup droidloom --with google-play --agreed --start-over".to_string()));
    state(&trial, "ready", "null");
    assert!(!sets_up(&trial, PLAY).unwrap() && !began(&trial), "there already");
    state(&trial, "no_droidloom", "null");
    assert!(sets_up(&trial, agreed).unwrap(), "a restart is needed");
    // (Agreed to, and not needed: nothing is emptied.)
    assert!(trial.asked_whole().contains(&"--json setup droidloom --with google-play --agreed".to_string()));
}

/// Ended after the password, the system's packages could be left half installed.
#[test]
fn a_setup_is_stopped_only_before_it_begins() {
    let trial = Trial::new("play-stop");
    state(&trial, "no_droidloom", "null");
    let place = Place { home: None, apart: true };
    let mut asked = 0;
    let stopped = set_up_with(&Nothing, &trial.dirs, place, PLAY, None, &mut |_, _| false);
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert!(!trial.asked_whole().iter().any(|line| line.contains("setup")));
    // Stopped while it is at it: it goes on to its end.
    trial.says("setup.slow", "");
    let root = trial.root.clone();
    let mut going = |_: u64, _: Option<u64>| {
        asked += 1;
        !std::fs::read_to_string(root.join("asked")).unwrap_or_default().contains("setup")
    };
    let done = set_up_with(&Nothing, &trial.dirs, place, PLAY, None, &mut going);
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
    assert_eq!(microg_with(&trial.dirs, None, true, false), MicroG::NotOffered, "an older Teacake");
    state(&trial, "no_droidloom", "null");
    let has = |services: &str| {
        let engine = format!(r#"{{"id":"{ENGINE}","installed":true,"services":{services}}}"#);
        trial.says("engines.says", &format!(r#"{{"ok":true,"data":[{engine}]}}"#));
        microg_with(&trial.dirs, None, true, false)
    };
    assert_eq!(has("null"), MicroG::CanBeAdded);
    assert_eq!(has("\"microg\""), MicroG::Here);
    assert_eq!(microg_with(&trial.dirs, None, false, false), MicroG::NotOffered, "apps are not kept apart here");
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
        assert_eq!(microg_with(&trial.dirs, None, true, false), is, "{said}");
        let on_a_tv = if is == MicroG::CanBeAdded { MicroG::NotOffered } else { is };
        assert_eq!(microg_with(&trial.dirs, None, true, true), on_a_tv, "no remote reaches the password");
    }
}

#[test]
fn a_setup_that_did_not_go_through_says_so() {
    let trial = Trial::new("play-refused");
    state(&trial, "no_droidloom", "null");
    trial.fails("setup", "cancelled", "");
    assert!(matches!(sets_up(&trial, PLAY), Err(Error::Cancelled)));
    trial.fails("setup", "needs_new_storage", "no");
    let said = format!("{:?}", sets_up(&trial, PLAY).unwrap_err());
    assert!(said.contains("Nothing was changed"), "{said}");
    // microG is not told of as if it were Google Play.
    for program in DROIDLOOMS_PROGRAMS {
        trial.says(&format!("bin/{program}"), "");
    }
    state(&trial, "not_added", "\"no_wayland\"");
    assert_eq!(microg_with(&trial.dirs, None, true, false), MicroG::NotOffered);
    let said = format!("{:?}", sets_up(&trial, With::MicroG).unwrap_err());
    assert!(!said.contains("Google Play"), "{said}");
}

#[test]
fn an_app_removed_inside_android_is_gone_here_once_it_is_started() {
    let trial = Trial::new("play-gone");
    state(&trial, "ready", "null");
    trial.says("installs-at-once", "");
    let run = gets(&trial, 5_000).unwrap().unwrap();
    assert!(start_in_droidloom(&trial.dirs, &run).unwrap().unwrap());
    trial.fails("launch", "launch", "the app closed right after its start");
    assert!(start_in_droidloom(&trial.dirs, &run).unwrap().is_err() && run.is_file(), "still there");
    trial.fails("launch", "not_installed", "no engine has the app");
    assert!(!start_in_droidloom(&trial.dirs, &run).unwrap().unwrap());
    assert!(!run.exists());
    assert!(start_in_droidloom(&trial.dirs, Path::new("/usr/bin/tern")).is_none(), "none of Android's");
}

/// Nothing is asked about for ever: not once the app was had elsewhere, removed, or never came.
#[test]
fn what_is_awaited_is_forgotten_in_time() {
    let trial = Trial::new("play-forgets");
    state(&trial, "ready", "null");
    let mark = runner_home(&trial.dirs).join("from-play").join(PACKAGE);
    let asks = || {
        assert_eq!(gets(&trial, 50).unwrap(), None);
        assert!(mark.is_file());
    };
    asks();
    let run = trial.install(SIGNER).unwrap();
    assert!(!mark.exists(), "had from elsewhere");
    std::fs::create_dir_all(mark.parent().unwrap()).unwrap();
    std::fs::write(&mark, ID).unwrap();
    remove(&trial.dirs, &run).unwrap();
    assert!(!mark.exists(), "removed");
    asks();
    kept_from_play(&trial.dirs, &Library::default());
    assert!(mark.is_file());
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(31 * 24 * 60 * 60);
    std::fs::File::options().write(true).open(&mark).unwrap().set_modified(long_ago).unwrap();
    kept_from_play(&trial.dirs, &Library::default());
    assert!(!mark.exists(), "never came");
}

/// Only what its makers call a game, and only what Crumpet put in the library.
#[test]
fn games_are_told_from_other_apps_by_what_teacake_says() {
    let trial = Trial::new("play-games");
    state(&trial, "ready", "null");
    trial.says("installs-at-once", "");
    let run = gets(&trial, 5_000).unwrap().unwrap();
    let library = kept_from_play(&trial.dirs, &Library::default())[0].entry(1);
    assert_eq!(library.path.as_deref().map(Path::new), Some(run.as_path()));
    let library = [library];
    let says = |game: &str| {
        let app = format!(r#"{{"package":"{PACKAGE}","label":"Mines","engine":"droidloom"{game}}}"#);
        trial.says("list.says", &format!(r#"{{"ok":true,"data":[{app}]}}"#));
        games_here(&trial.dirs, &library)
    };
    for not_known in ["", r#","game":null"#, r#","game":false,"icon":null"#] {
        assert!(says(not_known).is_empty(), "{not_known}");
    }
    let games = says(r#","game":true,"icon":"/home/x/mines.png""#);
    assert_eq!((games.len(), games[0].id.to_string().as_str(), games[0].installed), (1, ID, true));
    assert_eq!(games[0].icon, "/home/x/mines.png");
    assert_eq!(says(r#","game":true,"icon":"https://example.org/a.png""#)[0].icon, "", "a file here, or none");
    assert!(games_here(&trial.dirs, &[]).is_empty());
}
