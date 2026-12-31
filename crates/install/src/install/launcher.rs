//! Opening a game in its maker's own launcher (Battle.net, Ubisoft Connect, the EA app,
//! Rockstar's): see `crumpet_fetch::launchers`.
//!
//! The launcher has to be on the device: where it is not, the error names it, for a client
//! to put it in and ask again.
//! What it is told as it starts is the one word its maker's program knows the game by. It
//! signs the person in, installs the game and starts it; nothing here does any of that.
//!
//! - **On Windows** it is looked for in the two Program Files folders.
//! - **On Linux** in the folders of the Windows programs set up here (`winrun`), and it is
//!   started as it was set up, with the same Proton and settings. [One set up by another
//!   program, such as Lutris or Heroic, is not found.]
//! - **On a Mac** in Applications.
//!
//! \[Run for real on Arch on 2026-12-24, with nobody signed in: Battle.net, Ubisoft Connect
//! and the EA app were set up through Proton and opened from a game, each as far as its
//! sign-in page. Battle.net wrote down which game it was asked for, and a second game
//! reached the one that was open. Not tried: Rockstar's launcher, whose installer has terms
//! to be accepted; an account, a download or a game; Windows and a Mac.\]

use super::{Dirs, Outcome};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::launchers::{asked_in, Program};
use crumpet_fetch::model::Asset;
use crumpet_fetch::platform::Platform;
use std::path::{Path, PathBuf};

/// The two folders Windows keeps programs in, inside a drive.
const PROGRAMS: [&str; 2] = ["Program Files (x86)", "Program Files"]; // (not shown)

/// The launcher's program below one of `roots`, the likelier path first.
fn below(roots: &[PathBuf], program: &Program) -> Option<PathBuf> {
    program.paths.iter().find_map(|path| roots.iter().find_map(|root| one_at(root, path)))
}

/// The file at a path below `root`, where a `*` stands for a folder named after a version:
/// the newest of them that has it.
fn one_at(root: &Path, path: &str) -> Option<PathBuf> {
    let Some((before, after)) = path.split_once("/*/") else {
        return Some(root.join(path)).filter(|file| file.is_file());
    };
    let mut versions: Vec<(Vec<u64>, PathBuf)> = std::fs::read_dir(root.join(before))
        .ok()?
        .flatten()
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            (name.split('.').map(|part| part.parse().unwrap_or(0)).collect(), entry.path().join(after))
        })
        .filter(|(_, file)| file.is_file())
        .collect();
    versions.sort();
    versions.pop().map(|(_, file)| file)
}

/// The folder of the launcher among the Windows programs set up here, and its program.
fn set_up(dirs: &Dirs, program: &Program) -> Option<(PathBuf, PathBuf)> {
    let mut folders: Vec<PathBuf> =
        std::fs::read_dir(crate::winrun::root(dirs)).ok()?.flatten().map(|entry| entry.path()).collect();
    folders.sort();
    folders.into_iter().filter(|folder| crate::winrun::is_set_up(folder)).find_map(|folder| {
        let drive = folder.join("prefix").join("drive_c");
        below(&PROGRAMS.map(|name| drive.join(name)), program).map(|file| (folder, file))
    })
}

/// Is this launcher on the device?
pub fn is_here(dirs: &Dirs, program: &Program) -> bool {
    match std::env::consts::OS {
        "linux" => set_up(dirs, program).is_some(),
        "macos" => !program.mac_app.is_empty() && Path::new(program.mac_app).is_dir(),
        _ => on_windows(program).is_some(),
    }
}

fn on_windows(program: &Program) -> Option<PathBuf> {
    let named = ["ProgramFiles(x86)", "ProgramFiles"]; // (not shown)
    let roots: Vec<PathBuf> = named.iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
    below(&roots, program)
}

/// Open the launcher on the game.
pub fn carry_out(dirs: &Dirs, asset: &Asset) -> Result<Outcome> {
    let (program, code) = asked_in(&asset.url)
        .ok_or_else(|| Error::Unsupported("That is not a game of a launcher known here.".into()))?;
    let words = program.words(code);
    let missing = || crate::said::needs_launcher(&asset.name, program.page(&Platform::detect()));
    match std::env::consts::OS {
        "linux" => {
            let (folder, file) = set_up(dirs, program).ok_or_else(missing)?;
            // Asked for nothing, it starts as it does by itself.
            // Asked for nothing it starts as it was set up to, unless that names a version
            // it may have replaced since.
            let kept_by_version = program.paths.iter().any(|path| path.contains("/*/"));
            let other = (!words.is_empty() || kept_by_version).then_some(file.as_path());
            let start = crate::winrun::launcher_for(&folder, other)?;
            super::launch::launch_with(&start, &words)?;
        }
        "macos" => {
            if !is_here(dirs, program) {
                return Err(missing());
            }
            let mut said = vec!["-a".to_string(), program.mac_app.to_string()];
            if !words.is_empty() {
                said.push("--args".to_string()); // (not shown)
                said.extend(words.iter().cloned());
            }
            super::launch::launch_with(Path::new("/usr/bin/open"), &said)?;
        }
        _ => super::launch::launch_with(&on_windows(program).ok_or_else(missing)?, &words)?,
    }
    let name = &asset.name;
    let message = match words.is_empty() {
        false => format!("{name} is opening. It installs the game and starts it."),
        true => format!("{name} is opening. Choose the game there."),
    };
    Ok(Outcome { message, file: None, store_managed: false, flatpak_app: None, package: None, source: None })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crumpet_fetch::launchers::address;
    use crumpet_fetch::told::Action;

    fn dirs(root: &Path) -> Dirs {
        Dirs {
            downloads: root.join("dl"),
            applications: root.join("apps"),
            menu: root.join("menu"),
            flatpak: root.join("flatpak-program"),
            elevate: root.join("elevate-program"),
            terminal: None,
            flatpak_roots: vec![],
            programs: Vec::new(),
            cache: root.join("cache"),
            config: root.join("config"),
            desktop: None,
        }
    }

    fn game(launcher: &str, name: &str, code: &str) -> Asset {
        Asset { name: name.into(), url: address(launcher, code), ..Asset::default() }
    }

    /// Asked before an install starts: the launcher where it is not here, nothing once it is.
    #[test]
    fn a_launcher_that_is_missing_is_named_before_the_install_starts() {
        use crumpet_fetch::asset::{AssetInfo, Format};
        let folder = std::env::temp_dir().join(format!("crumpet-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let dirs = dirs(&folder);
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let asset = game("battle-net", "Battle.net", "WTCG");
        let info = AssetInfo { format: Format::LauncherGame, ..crumpet_fetch::asset::classify("a.AppImage").unwrap() };
        let plan = crumpet_fetch::plan::plan(&asset, &info, &platform);
        let verdict = crumpet_fetch::compat::evaluate(&info, &platform);
        let option = crumpet_fetch::model::InstallOption { asset, info, verdict, plan };
        let first = crate::needs::first(&platform, &dirs, &option).unwrap();
        assert_eq!(
            (first.name.as_str(), first.any[0].to_string().as_str()),
            ("Battle.net", "winget:Blizzard.BattleNet")
        );

        let own = crate::winrun::root(&dirs).join("somewhere");
        let here = own.join("prefix/drive_c/Program Files (x86)/Battle.net");
        std::fs::create_dir_all(&here).unwrap();
        std::fs::write(here.join("Battle.net.exe"), "MZ").unwrap();
        std::fs::write(own.join("run"), "#!/bin/sh\n").unwrap();
        assert_eq!(crate::needs::first(&platform, &dirs, &option), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// As the EA app keeps itself (seen on Arch, 2026-12-24).
    #[test]
    fn a_launcher_kept_by_version_is_found_in_its_newest() {
        let folder = std::env::temp_dir().join(format!("crumpet-versions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for version in ["13.9.0", "13.847.2", "VC"] {
            let here = folder.join("EA Desktop").join(version).join("EA Desktop");
            std::fs::create_dir_all(&here).unwrap();
            if version != "VC" {
                std::fs::write(here.join("EALauncher.exe"), "MZ").unwrap();
            }
        }
        let found = one_at(&folder, "EA Desktop/*/EA Desktop/EALauncher.exe").unwrap();
        assert_eq!(found, folder.join("EA Desktop/13.847.2/EA Desktop/EALauncher.exe"));
        assert_eq!(one_at(&folder, "EA Desktop/*/Other.exe"), None);
        assert_eq!(one_at(&folder, "EA Desktop/EA Desktop/EALauncher.exe"), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_launcher_is_opened_on_the_game_as_it_was_set_up_or_its_page_is_named() {
        let folder = std::env::temp_dir().join(format!("crumpet-launcher-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let dirs = dirs(&folder);
        let missing = match carry_out(&dirs, &game("battle-net", "Battle.net", "WTCG")) {
            Err(e) => e.told("Hearthstone"),
            Ok(_) => panic!("it is not here"),
        };
        assert_eq!(missing.summary, "Hearthstone needs Battle.net.");
        assert!(matches!(&missing.action, Action::InstallFirst(first)
            if first.any[0].to_string() == "winget:Blizzard.BattleNet" && first.name == "Battle.net"));

        // Set up as its run recipe does: another program starts it, with a word of its own.
        let own = crate::winrun::root(&dirs).join("somewhere-battle.net-setup");
        let here = own.join("prefix/drive_c/Program Files (x86)/Battle.net");
        std::fs::create_dir_all(&here).unwrap();
        std::fs::write(here.join("Battle.net.exe"), "MZ").unwrap();
        std::fs::write(here.join("Battle.net Launcher.exe"), "MZ").unwrap();
        let heard = folder.join("heard");
        let runner = folder.join("umu-run");
        crate::test_program::a_program(
            &runner,
            &format!(
                "#!/bin/sh\nprintf '%s|' \"$@\" \"$WINEPREFIX\" \"$PROTON_VERB\" > '{0}.part'\nmv '{0}.part' '{0}'\n",
                heard.display()
            ),
        );
        let word = ["--in-process-gpu".to_string()];
        crate::winrun::write_launcher_with(&own, &runner, &here.join("Battle.net Launcher.exe"), &word).unwrap();
        let program = asked_in(&address("battle-net", "WTCG")).unwrap().0;
        assert!(is_here(&dirs, program));
        let done = carry_out(&dirs, &game("battle-net", "Battle.net", "WTCG")).unwrap();
        assert!(done.file.is_none() && done.message.starts_with("Battle.net is opening."), "{}", done.message);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !heard.exists() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let said = std::fs::read_to_string(&heard).unwrap();
        let wanted = format!(
            "{}|--in-process-gpu|--exec=launch WTCG|{}|run|",
            here.join("Battle.net.exe").display(),
            own.join("prefix").display()
        );
        assert_eq!(said, wanted);
        // The launcher itself still starts as it did.
        assert!(std::fs::read_to_string(own.join("run")).unwrap().contains("Battle.net Launcher.exe"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
