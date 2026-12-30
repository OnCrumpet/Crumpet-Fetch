//! What GOG Galaxy has installed: on Windows a key of the registry for each game, on a Mac
//! the note GOG puts into each game's app. Galaxy's own database is not opened: it also
//! holds what the person is signed in with.
//!
//! \[The registry's keys as Playnite (MIT) reads them. Neither was tried on a real one.\]

use super::*;

pub(super) fn find(finder: &mut Finder) {
    match finder.places.os {
        Os::Windows => on_windows(finder),
        Os::MacOs => on_a_mac(finder),
        _ => {}
    }
}

const KEYS: [&str; 2] = ["HKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\GOG.com", "HKEY_LOCAL_MACHINE\\SOFTWARE\\GOG.com"]; // (not shown)

fn on_windows(finder: &mut Finder) {
    let sections: Vec<registry::Section> =
        KEYS.iter().flat_map(|key| finder.registry(&[Launcher::GogGalaxy], key)).collect();
    let ends = |section: &registry::Section, end: &str| section.key.to_lowercase().ends_with(end);
    let galaxy = sections.iter().find(|section| ends(section, "\\galaxyclient\\paths"));
    let program = galaxy.and_then(|paths| whole_path(paths.get("client"))).map(|dir| dir.join("GalaxyClient.exe")); // (not shown)
                                                                                                                    // Without Galaxy these are games installed by GOG's plain installers: nothing starts
                                                                                                                    // them through it.
    let Some(program) = program else { return };
    let mut seen = std::collections::HashSet::new();
    for game in sections.iter().filter(|section| ends(section, &format!("\\games\\{}", section.name().to_lowercase())))
    {
        let id = game.name();
        let Some(folder) = whole_path(game.get("path")) else { continue };
        // (What depends on another game is an add-on to it.)
        if !game.get("dependsOn").is_empty() || !seen.insert(id.to_string()) {
            continue;
        }
        let words = vec![
            "/command=runGame".to_string(), // (not shown)
            format!("/gameId={id}"),        // (not shown)
            format!("/path={}", folder.display()),
        ];
        let through = Through {
            program: Some(program.clone()),
            folder: Some(folder),
            ..Through::new(Launcher::GogGalaxy, Ask::Words(words))
        };
        finder.add(AppId::new(SourceKind::Gog, id), game.get("gameName"), through);
        // (not shown)
    }
}

/// A Mac's game is an app with GOG's note in it. No way to ask Galaxy there to start a game
/// is known, so the game's page in it is opened.
fn on_a_mac(finder: &mut Finder) {
    for app in finder.places.applications.iter().flat_map(|dir| folders_in(dir)) {
        let Some((id, name)) = noted_in(finder, Launcher::GogGalaxy, &app.join("Contents/Resources")) else { continue }; // (not shown)
        let address = format!("goggalaxy://openGameView/{id}"); // (not shown)
        let through =
            Through { folder: Some(app), only_page: true, ..Through::new(Launcher::GogGalaxy, Ask::Address(address)) };
        finder.add(AppId::new(SourceKind::Gog, id), &name, through);
    }
}

/// GOG's number and name of the game in a folder, from the note GOG puts there
/// (`goggame-1207658924.info`). An add-on's own note names the game it is for.
pub(super) fn noted_in(finder: &mut Finder, launcher: Launcher, folder: &Path) -> Option<(String, String)> {
    let notes: Vec<PathBuf> = files_in(folder)
        .into_iter()
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("goggame-") && name.ends_with(".info")
        })
        .collect();
    notes.into_iter().find_map(|path| {
        let note = finder.json(launcher, &path)?;
        let (id, root) = (said(&note, "gameId"), said(&note, "rootGameId")); // (not shown)
        let is_game = root.is_empty() || root == id;
        (is_game && !id.is_empty()).then(|| (id.to_string(), said(&note, "name").to_string()))
    })
}
