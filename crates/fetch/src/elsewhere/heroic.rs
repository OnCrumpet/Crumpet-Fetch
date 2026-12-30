//! What Heroic has installed: GOG's, Epic's and Amazon's games, and those the person added
//! themselves. It keeps a list for each, some by the programs it is made of (legendary for
//! Epic, nile for Amazon).
//!
//! Beside those lists lie `auth.json`, `user.json` and Heroic's own settings, which hold the
//! person's sign-ins. None of them is opened, nor is its store of pages: a GOG game's name
//! is read from the game's own folder.
//!
//! Its form was read in Heroic's source (GPL-3.0) on 2026-12-29; none of its code is here.

use super::*;
use serde_json::Value;

const HEROIC: Launcher = Launcher::Heroic;

pub(super) fn find(finder: &mut Finder) {
    let places = finder.places;
    within(finder, &places.config.join("heroic"), false);
    if places.os == Os::Linux {
        within(finder, &places.sandbox(HEROIC).join("config/heroic"), true);
    }
}

fn within(finder: &mut Finder, home: &Path, flatpak: bool) {
    if !home.is_dir() {
        return;
    }
    let times = finder.json(HEROIC, &home.join("store/timestamp.json")).unwrap_or_default();
    let add = |finder: &mut Finder, runner: &str, app: &str, id: AppId, name: &str, folder: Option<PathBuf>| {
        let through = Through {
            flatpak,
            folder,
            ..Through::new(HEROIC, Ask::Address(format!("heroic://launch/{runner}/{app}")))
        }; // (not shown)
           // (Heroic's store takes a dot in a name for one thing within another, and every id of
           // Amazon's has some.)
        let time = app.split('.').try_fold(&times, |within, part| within.get(part)).cloned().unwrap_or_default();
        if !plain_word(app) {
            return None;
        }
        let copy = finder.add(id, name, through)?;
        // (In minutes.)
        copy.played = seconds(time.get("totalPlayed").and_then(Value::as_f64).unwrap_or(0.0), 60.0); // (not shown)
        copy.last = unix_of(said(&time, "lastPlayed")); // (not shown)
        Some(finder.found.copies.len() - 1)
    };

    let gog = finder.json(HEROIC, &home.join("gog_store/installed.json")).unwrap_or_default();
    for game in listed(gog.get("installed")).filter(|game| !is_add_on(game)) {
        let app = said(game, "appName"); // (not shown)
        let Some(folder) = whole_path(said(game, "install_path")) else { continue };
        let name = gog_name(finder, &folder);
        add(finder, "gog", app, AppId::new(SourceKind::Gog, app), &name, Some(folder));
    }

    let epic = finder.json(HEROIC, &home.join("legendaryConfig/legendary/installed.json")).unwrap_or_default(); // (not shown)
    for (app, game) in entries(&epic).filter(|(_, game)| !is_add_on(game)) {
        let Some(folder) = whole_path(said(game, "install_path")) else { continue };
        // The store's id of it is in what legendary keeps of each game.
        let about = inside(&home.join("legendaryConfig/legendary/metadata"), &format!("{app}.json")); // (not shown)
        let about = about.and_then(|path| finder.json(HEROIC, &path)).unwrap_or_default();
        let space = about.get("metadata").map(|more| said(more, "namespace").to_lowercase()).unwrap_or_default();
        let id = match crate::model::valid_key(SourceKind::Epic, &space) {
            true => AppId::new(SourceKind::Epic, space),
            false => id_at(HEROIC, flatpak, app),
        };
        add(finder, "legendary", app, id, said(game, "title"), Some(folder));
    }

    let amazon = finder.json(HEROIC, &home.join("nile_config/nile/installed.json")).unwrap_or_default();
    if amazon.as_array().is_some_and(|games| !games.is_empty()) {
        let owned =
            finder.json_of(HEROIC, &home.join("nile_config/nile/library.json"), MOST_OF_A_LIBRARY).unwrap_or_default();
        for game in listed(Some(&amazon)) {
            let app = said(game, "id");
            let Some(folder) = whole_path(said(game, "path")) else { continue };
            let named = listed(Some(&owned)).filter_map(|one| one.get("product")).find(|one| said(one, "id") == app);
            let name = match named.map(|one| said(one, "title")) {
                Some(title) if !title.is_empty() => title.to_string(),
                _ => folder_name(&folder),
            };
            add(finder, "nile", app, amazon_id(app), &name, Some(folder));
        }
    }

    let own = finder.json(HEROIC, &home.join("sideload_apps/library.json")).unwrap_or_default();
    for game in listed(own.get("games")) {
        let app = said(game, "app_name");
        let program = game.get("install").and_then(|install| whole_path(said(install, "executable")));
        // (One added without a program is a website, which Heroic opens in a window.)
        let web = !said(game, "browserUrl").is_empty(); // (not shown)
        let here = program.as_ref().is_some_and(|program| program.is_file());
        if game.get("is_installed").and_then(Value::as_bool) == Some(false) || !(web || here) {
            continue;
        }
        let folder = program.filter(|_| !web).and_then(|program| program.parent().map(Path::to_path_buf));
        let cover = said(game, "art_square").strip_prefix("file://").and_then(whole_path);
        let added = add(finder, "sideload", app, id_at(HEROIC, flatpak, app), said(game, "title"), folder);
        if let Some(copy) = added.and_then(|at| finder.found.copies.get_mut(at)) {
            copy.cover = picture(cover);
            copy.through.iter_mut().for_each(|through| through.own_name = true);
        }
    }
}

fn is_add_on(game: &Value) -> bool {
    game.get("is_dlc").and_then(Value::as_bool).unwrap_or(false)
}

fn entries(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten().take(MOST_ENTRIES)
}

/// Amazon's id of a game, as Crumpet writes it: without what each of them begins with.
pub(super) fn amazon_id(said: &str) -> AppId {
    let key = said.strip_prefix("amzn1.adg.product.").unwrap_or(said); // (not shown)
    AppId::new(SourceKind::Amazon, key.to_lowercase())
}

/// What a GOG game's own folder says it is called: a note of GOG's in one for Windows or
/// the Mac, the first line of `gameinfo` in one for Linux. Else what the folder is called.
fn gog_name(finder: &mut Finder, folder: &Path) -> String {
    let inner = folders_in(folder).into_iter().filter(|dir| dir.extension().is_some_and(|end| end == "app"));
    let noted = std::iter::once(folder.to_path_buf())
        .chain(inner.map(|app| app.join("Contents/Resources"))) // (not shown)
        .find_map(|dir| gog::noted_in(finder, HEROIC, &dir))
        .map(|(_, name)| name);
    let line = || {
        let text = read_file(&folder.join("gameinfo"), MOST_BYTES).ok().flatten()?;
        String::from_utf8_lossy(&text).lines().next().map(str::to_string)
    };
    noted.or_else(line).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| folder_name(folder))
}
