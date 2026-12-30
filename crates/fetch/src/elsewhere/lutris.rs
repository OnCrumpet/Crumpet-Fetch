//! What Lutris has set up, from its own list (`pga.db`). Who it is signed in as at the
//! stores is in files of its cache, which are not opened.
//!
//! Its form was read in Lutris's source (GPL-3.0) on 2026-12-29; none of its code is here.

use super::*;
use crate::sqlite::{table, Table};
use std::collections::HashSet;

const LUTRIS: Launcher = Launcher::Lutris;

/// What Lutris calls the launchers it installs, which are no games. (From its services'
/// `client_installer`, and the pages of its site.)
const LAUNCHERS: [&str; 7] = [
    "epic-games-store",
    "battlenet",
    "ea-app",
    "ubisoft-connect",
    "steam-wine",
    "gog-galaxy",
    "rockstar-games-launcher",
];

pub(super) fn find(finder: &mut Finder) {
    let places = finder.places;
    if places.os == Os::Linux {
        within(finder, &places.data, &places.home.join(".cache"), false);
        let sandbox = places.sandbox(LUTRIS);
        within(finder, &sandbox.join("data"), &sandbox.join("cache"), true);
    }
}

fn within(finder: &mut Finder, data: &Path, cache: &Path, flatpak: bool) {
    let list = data.join("lutris/pga.db");
    let Some(db) = finder.read_of(LUTRIS, &list, MOST_OF_A_LIBRARY) else { return };
    let Some(games) = table(&db, "games") else {
        finder.unread(LUTRIS, &list);
        return;
    };
    let hidden = hidden(&db);
    let services = table(&db, "service_games");
    let libraries = crate::source::steam::libraries_of(&finder.places.steam_roots);
    for row in games.rows.iter().take(MOST_ENTRIES) {
        let text = |column: &str| games.get(row, column).text();
        let number = |column: &str| games.get(row, column).number();
        let id = number("id") as i64;
        if number("installed") != 1.0 || number("hidden") == 1.0 || id < 1 || hidden.contains(&id) {
            continue;
        }
        // Another launcher, put there by Lutris so that its games can be.
        if LAUNCHERS.contains(&text("slug")) {
            continue;
        }
        let through = Through {
            flatpak,
            folder: whole_path(text("directory")),
            // A console's game bears the name of another, which a store sells. And one that is
            // from no store and no installer of Lutris's was added by hand, its name typed.
            own_name: !matches!(text("platform").to_lowercase().as_str(), "" | "linux" | "windows" | "web" | "browser")
                || (text("service").is_empty() && text("installer_slug").is_empty()),
            ..Through::new(LUTRIS, Ask::Address(format!("lutris:rungameid/{id}"))) // (not shown)
        };
        let store = in_a_store(text("service"), text("service_id"), services.as_ref());
        // What Steam or Flatpak installed for Lutris is taken off without Lutris hearing of
        // it: whether it is here is asked of them. (Lutris also installs a game of Steam's
        // another way, into a folder it names. And where no Steam's folder is known here,
        // nobody can be asked: Lutris's word stands.)
        let gone = store.as_ref().is_some_and(|id| match id.source {
            SourceKind::Flathub => !crate::source::flathub::can_be_started(&finder.places.flatpak_roots, &id.key),
            SourceKind::Steam if matches!(text("runner"), "" | "steam") && !libraries.is_empty() => {
                !crate::source::steam::is_installed(&libraries, &id.key)
            }
            _ => false,
        });
        if gone {
            continue;
        }
        let key = store.unwrap_or_else(|| id_at(LUTRIS, flatpak, &id.to_string()));
        let Some(copy) = finder.add(key, text("name"), through) else { continue };
        // (In hours.)
        copy.played = seconds(number("playtime"), 3600.0);
        copy.last = seconds(number("lastplayed"), 1.0);
        // The pictures were in its cache before 0.5.15.
        let slug = text("slug");
        let covers = [data, cache].map(|dir| inside(&dir.join("lutris/coverart"), &format!("{slug}.jpg")));
        let icon = inside(&data.join("icons/hicolor/128x128/apps"), &format!("lutris_{slug}.png"));
        copy.cover = covers.into_iter().map(picture).find(|path| !path.is_empty()).unwrap_or_default();
        copy.icon = picture(icon);
    }
}

/// The games the person hid in Lutris (since 0.5.15 by a category of that name).
fn hidden(db: &[u8]) -> HashSet<i64> {
    let (Some(kinds), Some(links)) = (table(db, "categories"), table(db, "games_categories")) else {
        return HashSet::new();
    };
    let whole = |table: &Table, row: &[crate::sqlite::Value], column: &str| table.get(row, column).number() as i64;
    let named = kinds.rows.iter().find(|row| kinds.get(row, "name").text() == ".hidden");
    let Some(kind) = named.map(|row| whole(&kinds, row, "id")) else { return HashSet::new() };
    let rows = links.rows.iter().filter(|row| whole(&links, row, "category_id") == kind);
    rows.map(|row| whole(&links, row, "game_id")).collect()
}

/// The id at its store of a game Lutris took from there.
fn in_a_store(service: &str, id: &str, services: Option<&Table>) -> Option<AppId> {
    let found = match service {
        "gog" => AppId::new(SourceKind::Gog, id),
        "steam" => AppId::new(SourceKind::Steam, id),
        "amazon" => heroic::amazon_id(id),
        "flathub" => AppId::new(SourceKind::Flathub, id),
        // Lutris goes by Epic's name of the download; what the store goes by is in the
        // details it keeps.
        "egs" => {
            let services = services?;
            let row = services
                .rows
                .iter()
                .find(|row| services.get(row, "service").text() == "egs" && services.get(row, "appid").text() == id)?;
            let about: serde_json::Value = serde_json::from_str(services.get(row, "details").text()).ok()?;
            AppId::new(SourceKind::Epic, said(&about, "namespace").to_lowercase())
        }
        _ => return None,
    };
    crate::model::valid_key(found.source, &found.key).then_some(found)
}
