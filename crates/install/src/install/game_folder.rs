//! Where the files of an installed game are, whichever store it came from: what
//! [`crumpet_fetch::made`] reads its engine from.

use super::{amazon, epic, gog, itch, Dirs};
use crate::{gog_saves, winrun};
use crumpet_fetch::model::{AppId, SourceKind};
use std::path::{Path, PathBuf};

/// The folder with the files of the game `id`, where it is installed: by Steam in one of
/// its `libraries` (see `crumpet_fetch::source::steam::default_libraries`), else by the
/// store, whose record of it has what starts it, `program`. `None` where it is not known,
/// or where the folder holds more than the game's own files. (Of a copy that another launcher
/// has, `crumpet_fetch::elsewhere::Through::folder` says it.)
pub fn game_folder(dirs: &Dirs, libraries: &[PathBuf], id: &AppId, program: Option<&Path>) -> Option<PathBuf> {
    let set_up = |program| winrun::folder_of(dirs, program);
    let folder = match id.source {
        SourceKind::Steam => crumpet_fetch::source::steam::installed_folder(libraries, &id.key)?.0,
        SourceKind::Gog => {
            let program = program?;
            match set_up(program) {
                Some(windows) => gog_saves::install_folder(&windows.join("prefix"), id.key.parse().ok()?)?,
                None => gog::folder_of(dirs, program)?,
            }
        }
        // (On Linux, Legendary and Nile put the game in a folder of its own beside the prefix.)
        SourceKind::Epic | SourceKind::Amazon => match (set_up(program?), id.source) {
            (Some(windows), _) => windows.join("game"),
            (None, SourceKind::Epic) => epic::folder_of(dirs, program?)?,
            (None, _) => amazon::folder_of(dirs, program?)?,
        },
        // (Beside what starts it. An installer for Windows put the game somewhere in its own
        // Windows, and there is no such folder.)
        SourceKind::Itch => set_up(program?).or_else(|| itch::folder_of(dirs, program?))?.join("game"),
        _ => return None,
    };
    folder.is_dir().then_some(folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_games_folder_is_found_whichever_store_put_it_there() {
        let base = std::env::temp_dir().join(format!("bilby-game-folder-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let dirs = Dirs {
            downloads: base.join("dl"),
            applications: base.join("apps"),
            menu: base.join("menu"),
            flatpak: base.join("flatpak-program"),
            elevate: base.join("elevate-program"),
            terminal: None,
            flatpak_roots: vec![],
            programs: Vec::new(),
            cache: base.join("cache"),
            config: base.join("config"),
            desktop: None,
        };
        let made = |path: PathBuf| {
            fs::create_dir_all(&path).unwrap();
            path
        };
        let of = |id: &str, program: Option<&Path>, libraries: &[PathBuf]| {
            game_folder(&dirs, libraries, &AppId::parse(id).unwrap(), program)
        };

        // Steam: by its own list, whatever started it.
        let library = made(base.join("steam/steamapps"));
        let portal = made(library.join("common/Portal 2"));
        let manifest =
            "\"AppState\"\n{\n\t\"appid\"\t\t\"620\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"Portal 2\"\n}\n";
        fs::write(library.join("appmanifest_620.acf"), manifest).unwrap();
        assert_eq!(of("steam:620", None, &[library]), Some(portal));
        assert_eq!(of("steam:620", None, &[]), None);

        // A game for this system, and one set up for Windows, from GOG.
        let own = made(dirs.applications.join("GOG/Tidewave"));
        assert_eq!(of("gog:1207658924", Some(&own.join("start.sh")), &[]), Some(own));
        let windows = made(winrun::root(&dirs).join("Tidewave"));
        let run = windows.join("run");
        assert_eq!(of("gog:1207658924", Some(&run), &[]), None, "nothing of it is there yet");
        let game = made(windows.join("prefix/drive_c/GOG Games/Tidewave"));
        fs::write(game.join("goggame-1207658924.info"), "{}").unwrap();
        assert_eq!(of("gog:1207658924", Some(&run), &[]), Some(game));

        // Epic's, beside its prefix or in a folder of its own; Amazon's.
        assert_eq!(of("epic:tidewave", Some(&run), &[]), None);
        let game = made(windows.join("game"));
        assert_eq!(of("epic:tidewave", Some(&run), &[]), Some(game.clone()));
        assert_eq!(of("amazon:tidewave", Some(&run), &[]), Some(game.clone()));
        let own = made(dirs.applications.join("Epic/Tidewave"));
        assert_eq!(of("epic:tidewave", Some(&own.join("bin/tidewave.exe")), &[]), Some(own));
        let own = made(dirs.applications.join("Amazon/Tidewave"));
        assert_eq!(of("amazon:tidewave", Some(&own.join("tidewave.exe")), &[]), Some(own));

        // itch.io's, beside what starts it, for this system and with a Windows of its own.
        assert_eq!(of("itch:glasswing/tidewave", Some(&run), &[]), Some(game.clone()));
        fs::remove_dir(&game).unwrap();
        assert_eq!(of("itch:glasswing/tidewave", Some(&run), &[]), None, "an installer put it elsewhere");
        let own = made(dirs.applications.join("itch/Tidewave/game"));
        assert_eq!(of("itch:glasswing/tidewave", Some(&own.with_file_name("start.sh")), &[]), Some(own.clone()));
        assert_eq!(of("itch:glasswing/tidewave", Some(&own.join("bin/tidewave.exe")), &[]), Some(own));

        // Anything else: its folder may hold more than itself.
        assert_eq!(of("github:tidewave/tidewave", Some(Path::new("/usr/bin/tidewave")), &[]), None);
        assert_eq!(of("gog:1207658924", None, &[]), None);
        fs::remove_dir_all(&base).unwrap();
    }
}
