//! What Epic's own launcher has installed, on Windows and on a Mac: one small file of JSON
//! for each game (`*.item`), beside nothing of who is signed in.
//!
//! \[The files' form as Playnite (MIT) reads it. No real one was read here.\]

use super::*;

pub(super) fn find(finder: &mut Finder) {
    let places = finder.places;
    let folder = match places.os {
        Os::Windows => places.shared.join("Epic/EpicGamesLauncher/Data/Manifests"), // (not shown)
        Os::MacOs => places.data.join("Epic/EpicGamesLauncher/Data/Manifests"),     // (not shown)
        _ => return,
    };
    for path in files_in(&folder).into_iter().filter(|path| path.extension().is_some_and(|end| end == "item")) {
        let Some(item) = finder.json(Launcher::Epic, &path) else { continue };
        let kinds: Vec<&str> = listed(item.get("AppCategories")).filter_map(|kind| kind.as_str()).collect();
        // (An add-on that is a program of its own is one that can be started.)
        let add_on = kinds.contains(&"addons") && !kinds.contains(&"addons/launchable");
        let engine = kinds.iter().any(|kind| kind.starts_with("plugins"))
            || listed(item.get("CompatibleApps")).filter_map(|app| app.as_str()).any(|app| app.starts_with("UE_"));
        if add_on || engine || item.get("bIsIncompleteInstall").and_then(|it| it.as_bool()) == Some(true) {
            continue;
        }
        let (space, number, app) =
            (said(&item, "CatalogNamespace"), said(&item, "CatalogItemId"), said(&item, "AppName")); // (not shown)
        let Some(folder) = whole_path(said(&item, "InstallLocation")) else { continue };
        if ![space, number, app].into_iter().all(plain_word) {
            continue;
        }
        let address = format!("com.epicgames.launcher://apps/{space}%3A{number}%3A{app}?action=launch&silent=true"); // (not shown)
        let through = Through { folder: Some(folder), ..Through::new(Launcher::Epic, Ask::Address(address)) };
        finder.add(AppId::new(SourceKind::Epic, space.to_lowercase()), said(&item, "DisplayName"), through);
    }
}
