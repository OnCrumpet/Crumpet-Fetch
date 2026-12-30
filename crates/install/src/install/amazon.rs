//! Installing a game from the person's own Amazon Games library: Nile downloads it with
//! their sign-in (see `nile`), and it is set up to be started from here.
//!
//! - **On Linux** the game is for Windows. It goes into a folder of its own with a Windows
//!   of its own beside it, as every Windows program does (`winrun`), and runs through
//!   Proton with the fixes the umu database has for it.
//! - **On Windows** it goes into `Applications/Amazon/<key>/`. [There the program is started
//!   as it is, without the words and surroundings a game may ask for.]
//!
//! [Run against a stand-in for Nile. No real game has been installed yet. A run recipe for
//! the game is not looked for.]

use super::{Dirs, Outcome};
use crumpet_fetch::account::{amazon_key_in, AMAZON_PRODUCT};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::model::Asset;
use crumpet_fetch_accounts::amazon_account;
use std::path::{Path, PathBuf};

/// The folder of a game Nile put here on Windows, if `program` is inside one: removing the
/// game is removing that folder.
pub fn folder_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    let games = dirs.applications.join("Amazon");
    let inside = program.strip_prefix(&games).ok()?;
    let first = inside.components().next()?;
    let own = !first.as_os_str().to_string_lossy().starts_with('.');
    (own && inside.components().count() > 1).then(|| games.join(first))
}

/// Download the game and set it up. See the module's own words.
pub fn carry_out(
    http: &dyn Http,
    dirs: &Dirs,
    asset: &Asset,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    let key = amazon_key_in(&asset.url)
        .ok_or_else(|| Error::Unsupported("That is not a game from an Amazon library.".into()))?;
    let kept = amazon_account::lent().ok_or_else(crate::said::sign_in_to_amazon)?;
    let through_proton = cfg!(target_os = "linux");
    // (Said before the game is fetched. Fetching what runs it asks for no Python: the game
    // was called set up, and nothing could start it.)
    if through_proton && crate::winrun::lacks_python(dirs) {
        return Err(crate::said::windows_needs_python());
    }
    let runner = match (through_proton, crate::winrun::find_runner(dirs)) {
        (false, _) => None,
        (true, Some(runner)) => Some(runner),
        // Before the game's many gigabytes, not after.
        (true, None) => Some(crate::winrun::fetch_runner(http, dirs, progress)?),
    };
    let windows = crate::winrun::folder_for(dirs, &asset.url);
    let folder = match through_proton {
        true => windows.join("game"),
        false => dirs.applications.join("Amazon").join(key),
    };
    super::journal::note("Nile is asking Amazon for the game.");
    let game = crate::nile::download(http, dirs, &kept, key, &folder, progress)?;
    super::journal::note("Every file on Amazon's list is here.");
    let program = match &runner {
        None => game.program.clone(),
        Some(runner) => {
            std::fs::create_dir_all(windows.join("prefix"))?;
            super::epic::know_game(http, &windows, "amazon", &format!("{AMAZON_PRODUCT}{key}")); // (not shown)
            crate::winrun::write_launcher_around(
                &windows,
                runner,
                &game.program,
                &game.words,
                Some(&game.from),
                &game.around,
            )?
        }
    };
    let message = match through_proton {
        true => "Downloaded from Amazon, checked, and set up to run through Proton.",
        false => "Downloaded from Amazon, checked, and put into your Applications folder.",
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::nile::tests::{device, NoNet, KEPT};

    #[test]
    fn a_game_is_set_up_started_with_what_it_looks_for_and_removed_whole() {
        let Some(dirs) = device("install") else { return };
        let runner = dirs.applications.join("Windows").join(".runner");
        std::fs::create_dir_all(&runner).unwrap();
        // A stand-in for Proton: says what it was given, and from where.
        let says = "#!/bin/sh\nprintf '%s|' \"$@\" \"$AMAZON_GAMES_FUEL_PRODUCT_SKU\" \"$FUEL_DIR\" \"$PWD\"\n";
        crate::test_program::a_program(&runner.join("umu-run"), says);
        let asset = Asset {
            name: "Amazon download".into(),
            size: 0,
            url: crumpet_fetch::account::amazon_download("0a1b-2c"),
            digest: None,
            info: None,
            adds_source: None,
            classic: false,
        };
        amazon_account::take_back();
        let said = carry_out(&NoNet, &dirs, &asset, &mut |_, _| true).unwrap_err().to_string();
        assert!(said.contains("Sign in to Amazon"), "{said}");
        amazon_account::lend(KEPT.to_string());
        // Fetched for an earlier game, on a device without Python: nothing could start with it.
        let its_own = std::fs::read_to_string(runner.join("umu-run")).unwrap();
        crate::test_program::a_program(&runner.join("umu-run"), "#!/usr/bin/env python3\n");
        let told = carry_out(&NoNet, &Dirs { programs: Vec::new(), ..dirs.clone() }, &asset, &mut |_, _| true);
        let python = crumpet_fetch::told::Action::Install(crumpet_fetch::told::Helper::Python);
        assert_eq!(told.unwrap_err().told("").action, python);
        crate::test_program::a_program(&runner.join("umu-run"), &its_own);
        let done = carry_out(&NoNet, &dirs, &asset, &mut |_, _| true).unwrap();
        amazon_account::take_back();
        let program = done.file.unwrap();
        let folder = crate::winrun::folder_of(&dirs, &program).unwrap();
        assert!(folder.file_name().unwrap().to_string_lossy().contains("0a1b-2c"), "one folder for each game");
        let heard = std::process::Command::new(&program).output().unwrap();
        let heard = String::from_utf8_lossy(&heard.stdout).to_string();
        assert!(heard.contains("Tide.exe|-w|a b|SKU|") && heard.contains("Legacy|"), "{heard}");
        assert!(heard.ends_with("/game/Bin|"), "{heard}");
        assert!(super::super::remove_placed(&dirs, &program) && !folder.exists());
    }

    #[test]
    fn a_games_folder_is_told_from_niles_own() {
        let Some(dirs) = device("folder") else { return };
        let games = dirs.applications.join("Amazon");
        assert_eq!(folder_of(&dirs, &games.join("0a1b/bin/tide.exe")), Some(games.join("0a1b")));
        assert_eq!(folder_of(&dirs, &games.join(".nile/nile-1")), None);
        assert_eq!(folder_of(&dirs, &games.join("loose.exe")), None);
    }
}
