use super::super::tests::*;
use super::super::*;
use super::{renew_with, Renewed};
use std::cell::Cell;

fn renews(trial: &Trial, http: &dyn Http, release: Option<Release>) -> Result<Renewed> {
    renew_with(http, &trial.dirs, release, &mut |_, _| true)
}

/// A computer where the store fetched Teacake and installed an app with it.
fn with_an_app(tag: &str) -> (Trial, Site) {
    let trial = Trial::new(tag);
    std::fs::remove_file(trial.root.join("bin/teacake")).unwrap();
    let program = TEACAKE.replace("@HERE@", &trial.root.display().to_string());
    let site = Site { program, fails: Cell::new(false) };
    trial.says("version", PINNED.version);
    trial.install_from(&site, Some(PINNED), SIGNER).unwrap();
    trial.asked();
    (trial, site)
}

const NEWER: Release = Release { version: "0.3.0", ..PINNED };

#[test]
fn teacake_and_its_engine_are_renewed_without_an_install() {
    let (trial, site) = with_an_app("renew");
    assert_eq!(renews(&trial, &Nothing, Some(PINNED)).unwrap(), Renewed::NotNeeded, "nothing is asked for");
    assert_eq!(trial.asked().len(), 0);
    // No connection: the ones that are here stay, and it is tried again.
    site.fails.set(true);
    assert_eq!(renews(&trial, &site, Some(NEWER)).unwrap(), Renewed::StillOld);
    site.fails.set(false);
    trial.says("version", "0.3.0");
    assert_eq!(renews(&trial, &site, Some(NEWER)).unwrap(), Renewed::Yes);
    assert_eq!(trial.asked(), ["setup"], "and no app is touched");
    assert_eq!(renews(&trial, &Nothing, Some(NEWER)).unwrap(), Renewed::NotNeeded, "once");
    assert_eq!(trial.asked().len(), 0);
}

/// The new Teacake came, and its engine did not: nothing else would say that it is old.
#[test]
fn an_engine_that_could_not_be_had_is_tried_again() {
    let (trial, site) = with_an_app("renew-again");
    trial.says("version", "0.3.0");
    trial.fails("setup", "no_engine", "no answer");
    assert_eq!(renews(&trial, &site, Some(NEWER)).unwrap(), Renewed::StillOld);
    std::fs::remove_file(trial.root.join("setup.fails")).unwrap();
    trial.asked();
    assert_eq!(renews(&trial, &Nothing, Some(NEWER)).unwrap(), Renewed::Yes);
    assert_eq!(trial.asked(), ["setup"]);
}

#[test]
fn nothing_is_fetched_where_no_app_needs_it() {
    let trial = Trial::new("renew-none");
    trial.install(SIGNER).unwrap();
    let run = std::fs::read(trial.folder().join("run")).unwrap();
    std::fs::remove_file(trial.folder().join("run")).unwrap();
    trial.says("version", "0.3.0");
    assert_eq!(renews(&trial, &Nothing, Some(NEWER)).unwrap(), Renewed::NotNeeded, "no app");
    std::fs::write(trial.folder().join("run"), run).unwrap();
    // Its engine was taken away by the person.
    trial.says("version", "0.3.0");
    std::fs::remove_dir_all(trial.root.join("flatpak")).unwrap();
    trial.asked();
    assert_eq!(renews(&trial, &Nothing, Some(NEWER)).unwrap(), Renewed::NotNeeded);
    assert_eq!(trial.asked().len(), 0);

    // An app in Droidloom has nothing to do with APK Starter.
    let (trial, _) = with_an_app("renew-droidloom");
    std::fs::write(trial.folder().join("engine"), "droidloom").unwrap();
    assert_eq!(renews(&trial, &Nothing, Some(NEWER)).unwrap(), Renewed::NotNeeded);

    // Another APK Starter is the one that runs the apps (see `no_other_engine`).
    let (trial, _) = with_an_app("renew-other");
    std::fs::write(trial.root.join("bin/apk-starter"), "").unwrap();
    assert_eq!(renews(&trial, &Nothing, Some(NEWER)).unwrap(), Renewed::NotNeeded);
}

/// The system's own Teacake is the system's to update. Its engine is this person's.
#[test]
fn the_engine_of_a_teacake_the_system_updated_is_renewed() {
    let trial = Trial::new("renew-system");
    trial.install(SIGNER).unwrap();
    trial.says("version", "0.3.0");
    trial.asked();
    assert_eq!(renews(&trial, &Nothing, Some(NEWER)).unwrap(), Renewed::Yes);
    assert_eq!(trial.asked(), ["setup"]);
    // Until the system has it, the person is to know: there is nothing to fetch in its place.
    trial.says("version", "0.1.2");
    assert_eq!(renews(&trial, &Nothing, Some(NEWER)).unwrap(), Renewed::SystemsIsOld);
    assert_eq!(renews(&trial, &Nothing, None).unwrap(), Renewed::SystemsIsOld, "nor for this processor");
}

#[test]
fn a_teacake_that_the_person_took_away_is_not_put_back() {
    let (trial, _) = with_an_app("renew-gone");
    std::fs::remove_file(runner_home(&trial.dirs).join("teacake")).unwrap();
    assert_eq!(renews(&trial, &Nothing, Some(NEWER)).unwrap(), Renewed::NotNeeded);
}

/// The person set it up themselves, or Crumpet was closed before it was written down: then
/// setting it up again changes nothing, which is no sign that it is old.
#[test]
fn an_engine_that_is_right_already_is_not_called_old() {
    let (trial, _) = with_an_app("renew-right");
    let official = trial.root.join("flatpak/app/io.github.Jimbambuli.ApkStarter/x86_64/stable/active");
    std::fs::create_dir_all(official).unwrap();
    let mark = runner_home(&trial.dirs).join("engine.version");
    let says = |matches: bool| {
        let engines = format!(r#"{{"ok":true,"data":[{{"id":"apk-starter","matches":{matches}}}]}}"#);
        trial.says("engines.says", &engines);
        std::fs::remove_file(&mark).ok();
        renews(&trial, &Nothing, Some(PINNED)).unwrap()
    };
    assert_eq!(says(false), Renewed::StillOld);
    assert_eq!(says(true), Renewed::NotNeeded);
    trial.asked();
    assert_eq!(renews(&trial, &Nothing, Some(PINNED)).unwrap(), Renewed::NotNeeded);
    assert_eq!(trial.asked().len(), 0, "and it is not set up each time");
}

/// There is one engine for the store's Teacake and the system's: the older does not put its
/// own over that of the newer.
#[test]
fn a_newer_teacake_of_the_systems_keeps_its_engine() {
    let (trial, _) = with_an_app("renew-newer");
    let systems = "#!/bin/sh\nif [ \"$*\" = --version ]; then echo teacake 0.9.0; exit; fi\n";
    let asked = trial.root.join("systems-asked");
    let systems = format!("{systems}echo \"$*\" >> \"{}\"\necho '{{\"ok\":true,\"data\":{{}}}}'\n", asked.display());
    crate::test_program::a_program(&trial.root.join("bin/teacake"), &systems);
    assert_eq!(renews(&trial, &Nothing, Some(PINNED)).unwrap(), Renewed::NotNeeded);
    assert_eq!(trial.asked().len(), 0, "the older one is not asked to");
    assert_eq!(std::fs::read_to_string(&asked).unwrap(), "--json setup apk-starter\n");
    // Another program of that name is not taken for one.
    let other = systems.replace("teacake 0.9.0", "cakes version 2026");
    std::fs::remove_file(&asked).unwrap();
    crate::test_program::a_program(&trial.root.join("bin/teacake"), &other);
    trial.says("version", "0.3.0");
    renews(&trial, &Nothing, Some(PINNED)).unwrap();
    assert!(trial.asked() == ["setup"] && !asked.exists());
}

/// Two Crumpet apps check for updates at the same time.
#[test]
fn the_engine_is_set_up_by_one_at_a_time() {
    let (trial, site) = with_an_app("renew-two");
    trial.says("version", "0.3.0");
    trial.says("setup.slow", "");
    std::thread::scope(|both| {
        let first = both.spawn(|| renews(&trial, &site, Some(NEWER)).unwrap());
        let second = renews(&trial, &site, Some(NEWER)).unwrap();
        assert!([first.join().unwrap(), second].contains(&Renewed::Yes));
    });
    assert_eq!(trial.asked(), ["setup"]);
}
