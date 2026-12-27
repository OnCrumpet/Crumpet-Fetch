//! Installing a game from the person's own Epic library: Legendary downloads it with
//! their sign-in (see `legendary`), and it is set up to be started from here.
//!
//! - **On Linux** the game is for Windows. It goes into a folder of its own with a Windows
//!   of its own beside it, as every Windows program does (`winrun`), and runs through
//!   Proton with the fixes the umu database has for it.
//! - **On Windows and macOS** it goes into `Applications/Epic/<game>/`.
//!
//! Extra content that is a download of its own goes into the game after it.
//!
//! [Run against a stand-in for Legendary. No real game has been installed yet. A run
//! recipe for the game is not looked for.]

use super::{Dirs, Outcome};
use crate::legendary;
use crumpet_fetch::account::epic_parts;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::model::Asset;
use crumpet_fetch_accounts::epic_account;
use std::path::{Path, PathBuf};

/// The folder of a game Legendary put here on Windows or macOS, if `program` is inside
/// one: removing the game is removing that folder.
pub fn folder_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    let games = dirs.applications.join("Epic");
    let inside = program.strip_prefix(&games).ok()?;
    let first = inside.components().next()?;
    let own = !first.as_os_str().to_string_lossy().starts_with('.');
    (own && inside.components().count() > 1).then(|| games.join(first))
}

/// Which game this starts, as Epic knows it: what [`legendary::words_to_start`] is asked
/// with. `None` for a program that is no game of Epic's.
pub fn app_of(dirs: &Dirs, program: &Path) -> Option<String> {
    if let Some(folder) = crate::winrun::folder_of(dirs, program) {
        let app = std::fs::read_to_string(folder.join(NOTE)).ok()?.trim().to_string();
        return crumpet_fetch::account::epic_app_ok(&app).then_some(app);
    }
    Some(folder_of(dirs, program)?.file_name()?.to_string_lossy().to_string())
}

/// What the game this starts is to be told, so that it starts signed in. Nothing where
/// it is no game of Epic's, nobody is signed in, or Epic cannot be reached: many games
/// start all the same, and one that will not says so itself.
pub fn words_for(dirs: &Dirs, kept: &dyn epic_account::Kept, program: &Path) -> Vec<String> {
    let Some(app) = app_of(dirs, program) else { return Vec::new() };
    // What it is always told is written into what starts it on Linux (`winrun`).
    // Elsewhere the program is started as it is.
    let always = if cfg!(target_os = "linux") { None } else { legendary::here(dirs, &app) };
    let mut words = always.map(|game| game.words).unwrap_or_default();
    words.extend(legendary::words_to_start(dirs, kept, &app).unwrap_or_default());
    words
}

/// Beside a game on Linux: the name Epic knows it by.
const NOTE: &str = "epic"; // (not shown)

/// Download the game and set it up. See the module's own words.
pub fn carry_out(
    http: &dyn Http,
    dirs: &Dirs,
    asset: &Asset,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    let (app, os) =
        epic_parts(&asset.url).ok_or_else(|| Error::Unsupported("That is not a game from an Epic library.".into()))?;
    let kept = epic_account::lent().ok_or_else(crate::said::sign_in_to_epic)?;
    let through_proton = cfg!(target_os = "linux");
    let runner = match (through_proton, crate::winrun::find_runner(dirs)) {
        (false, _) => None,
        (true, Some(runner)) => Some(runner),
        // Before the game's many gigabytes, not after.
        (true, None) => Some(crate::winrun::fetch_runner(http, dirs, progress)?),
    };
    let windows = crate::winrun::folder_for(dirs, &asset.url);
    let folder = match through_proton {
        true => windows.join("game"),
        false => dirs.applications.join("Epic").join(app),
    };
    super::journal::note("Legendary is asking Epic for the game.");
    let game = legendary::download(http, dirs, kept.as_ref(), app, os, &folder, progress)?;
    super::journal::note("Each piece is as Epic says it should be.");
    let program = match &runner {
        None => game.program.clone(),
        Some(runner) => {
            std::fs::create_dir_all(windows.join("prefix"))?;
            std::fs::write(windows.join(NOTE), app)?;
            know_game(http, &windows, "egs", app); // (not shown)
            let from = game.program.parent().unwrap_or(&game.folder);
            crate::winrun::write_launcher_from(&windows, runner, &game.program, &game.words, Some(from))?
        }
    };
    let message = match through_proton {
        true => "Downloaded from Epic, checked, and set up to run through Proton.",
        false => "Downloaded from Epic, checked, and put into your Applications folder.",
    };
    Ok(Outcome {
        message: message.to_string(),
        file: Some(program),
        store_managed: true,
        flatpak_app: None,
        package: None,
        source: None,
    })
}

/// Which game it is to the fixes Proton shares with Lutris and Heroic, as for GOG's: by the
/// store and what the store calls it. None of this can fail an install that is otherwise done.
pub(super) fn know_game(http: &dyn Http, folder: &Path, store: &str, app: &str) {
    match crate::umu::lookup(http, store, app) {
        Ok(known) => {
            if let Err(e) = crate::winrun::set_game(folder, known.as_deref().map(|game| (game, store))) {
                super::journal::note(format!("That could not be written down: {e}"));
            }
        }
        Err(e) => super::journal::note(format!("The umu database did not answer: {e}")),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::legendary::tests::{device, NoNet, Ring};
    use crumpet_fetch::account::epic_download;
    use crumpet_fetch_accounts::epic_account::Kept;
    use std::sync::Arc;

    #[test]
    fn a_game_is_set_up_started_signed_in_and_removed_whole() {
        let Some(dirs) = device("install") else { return };
        let runner = dirs.applications.join("Windows").join(".runner");
        std::fs::create_dir_all(&runner).unwrap();
        // A stand-in for Proton: says what it was given.
        crate::test_program::a_program(&runner.join("umu-run"), "#!/bin/sh\nprintf '%s|' \"$@\"\n");
        let asset = Asset {
            name: "Epic download".into(),
            size: 0,
            url: epic_download("Tide", "windows"),
            digest: None,
            info: None,
            adds_source: None,
            classic: false,
        };
        epic_account::take_back();
        let said = carry_out(&NoNet, &dirs, &asset, &mut |_, _| true).unwrap_err().to_string();
        assert!(said.contains("Sign in to Epic"), "{said}");
        let ring = Arc::new(Ring::default());
        ring.keep(r#"{"refresh_token":"r1","account_id":"7","displayName":"Ada"}"#, 0).unwrap();
        epic_account::lend(ring.clone());
        let done = carry_out(&NoNet, &dirs, &asset, &mut |_, _| true).unwrap();
        epic_account::take_back();
        let program = done.file.unwrap();
        let folder = crate::winrun::folder_of(&dirs, &program).unwrap();
        assert!(crate::winrun::is_set_up(&folder) && folder.join("game/bin/tide.exe").is_file());
        assert_eq!(app_of(&dirs, &program).as_deref(), Some("Tide"));
        let words = words_for(&dirs, ring.as_ref(), &program);
        assert_eq!(words.len(), 3);
        let heard = std::process::Command::new(&program).args(&words).output().unwrap();
        let heard = String::from_utf8_lossy(&heard.stdout).to_string();
        let told = "tide.exe|-windowed|-name=a b|-AUTH_LOGIN=unused|-AUTH_PASSWORD=once|-epicusername=Ada B|";
        assert!(heard.ends_with(told), "{heard}");
        // The one-time words are nowhere in what starts it.
        assert!(!std::fs::read_to_string(&program).unwrap().contains("AUTH_PASSWORD"));
        assert!(super::super::remove_placed(&dirs, &program) && !folder.exists());
        assert!(crate::legendary::here(&dirs, "Tide").is_none());
    }

    #[test]
    fn a_games_folder_is_told_from_legendarys_own() {
        let Some(dirs) = device("folder") else { return };
        let games = dirs.applications.join("Epic");
        assert_eq!(folder_of(&dirs, &games.join("Tide/bin/tide.exe")), Some(games.join("Tide")));
        assert_eq!(folder_of(&dirs, &games.join(".legendary/legendary-1")), None);
        assert_eq!(folder_of(&dirs, &games.join("loose.exe")), None);
    }
}
