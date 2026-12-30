//! Every game the person has, asked of each place they have games at.
//!
//! What an account owns is known from signing in to it; what it is called is asked of
//! the store once and kept; what is installed, and how long it was played, is read on
//! the device. `crumpet_fetch::games` makes one list of it.

use crate::steam_played;
use crumpet_fetch::account::{AmazonAccount, EpicAccount, GogAccount, ItchAccount, SteamAccount};
use crumpet_fetch::games::Copy;
use crumpet_fetch::http::Http;
use crumpet_fetch::library::InstalledApp;
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::source::{flathub, steam};
use crumpet_fetch::{gog_titles, steam_titles};
use std::path::{Path, PathBuf};

/// Where games may be, on this device and in the person's accounts.
pub struct Places<'a> {
    pub steam: Option<&'a SteamAccount>,
    pub gog: Option<&'a GogAccount>,
    pub epic: Option<&'a EpicAccount>,
    pub amazon: Option<&'a AmazonAccount>,
    pub itch: Option<&'a ItchAccount>,
    /// What Crumpet's apps installed (`Library::library`): GOG's, Epic's, Amazon's and itch.io's games among it.
    pub library: &'a [InstalledApp],
    pub flatpak_roots: &'a [PathBuf],
    /// Steam's own folders, and those it keeps games in (`source::steam`'s `roots` and
    /// `default_libraries`).
    pub steam_roots: &'a [PathBuf],
    pub steam_libraries: &'a [PathBuf],
    /// Where what a Steam sign-in learnt of the account's playing is kept.
    pub steam_played: &'a Path,
    pub cache: &'a Path,
}

/// The files in the cache folder that hold what an account owns, by name.
const STEAM: &str = "steam-owned.json";
const GOG: &str = "gog-owned.json";

/// The person signed out of this store: what its account owns is no longer kept here.
pub fn forget(cache: &Path, store: SourceKind) {
    let file = match store {
        SourceKind::Steam => STEAM,
        SourceKind::Gog => GOG,
        _ => return,
    };
    let _ = std::fs::remove_file(cache.join(file));
}

/// Every copy of every game at those places, for `games::joined`. The stores are asked
/// for the names not known yet for as long as `going` says to: with one that says no at
/// once, nothing is asked and what is known already comes back straight away.
pub fn copies(places: &Places, http: &dyn Http, going: &dyn Fn() -> bool) -> Vec<Copy> {
    let mut found = Vec::new();
    // Steam: what is installed, then what is owned.
    let kept = steam_played::kept(places.steam_played);
    let here = steam_played::of(places.steam_roots, places.steam.map(|account| account.steamid.as_str()));
    let played = steam_played::longer(kept, here);
    let timed = |mut copy: Copy| {
        if let Some(played) = copy.id.key.parse::<u32>().ok().and_then(|id| played.get(&id)) {
            (copy.played, copy.last) = (played.seconds, played.last);
        }
        copy
    };
    let installed = steam::installed_games(places.steam_libraries);
    // (What is installed and not owned by this account, a family member's or a free
    // game's, is asked about too: for its cover, and because a program is no game.)
    let mut asked: Vec<u32> = places.steam.map(|account| account.owned.clone()).unwrap_or_default();
    asked.extend(installed.iter().filter_map(|(id, _)| id.parse::<u32>().ok()));
    asked.sort_unstable();
    asked.dedup();
    let titles = steam_titles::of(http, &places.cache.join(STEAM), &asked, going);
    let not_a_game = |id: &str| titles.iter().any(|t| t.id.to_string() == id && !t.title.is_empty() && !t.is_a_game());
    for (id, name) in installed.iter().filter(|(id, _)| !not_a_game(id)) {
        found.push(timed(Copy { installed: true, ..Copy::new(SourceKind::Steam, id, name) }));
    }
    for title in titles.iter().filter(|title| title.is_a_game()) {
        let copy = Copy::new(SourceKind::Steam, title.id.to_string(), &title.title);
        found.push(timed(Copy {
            cover: title.cover.clone(),
            icon: title.icon.clone(),
            players: title.players,
            ..copy
        }));
    }
    // Epic: what is owned, which comes with its names and pictures.
    for game in places.epic.map(|epic| epic.owned.as_slice()).unwrap_or_default() {
        let copy = Copy::new(SourceKind::Epic, &game.namespace, &game.title);
        found.push(Copy { icon: game.picture.clone(), ..copy });
    }
    // Amazon: the same.
    for game in places.amazon.map(|amazon| amazon.owned.as_slice()).unwrap_or_default() {
        let icon = if game.icon.is_empty() { &game.wide } else { &game.icon };
        found.push(Copy { icon: icon.clone(), ..Copy::new(SourceKind::Amazon, &game.key, &game.title) });
    }
    // itch.io: the same, but for the tools, drawings and books it sells beside games.
    for game in places.itch.map(|itch| itch.owned.as_slice()).unwrap_or_default().iter().filter(|game| game.is_game()) {
        found.push(Copy { icon: game.cover.clone(), ..Copy::new(SourceKind::Itch, &game.key, &game.title) });
    }
    // GOG: what is owned. Then what Crumpet put on this device.
    if let Some(gog) = places.gog {
        let titles = gog_titles::of(http, &places.cache.join(GOG), &gog.owned, going);
        for title in titles.iter().filter(|title| title.is_a_game()) {
            let copy = Copy::new(SourceKind::Gog, title.id.to_string(), &title.title);
            found.push(Copy { icon: title.picture.clone(), ..copy });
        }
    }
    for app in places.library.iter().filter(|app| app.inside.is_empty()) {
        let Some(AppId {
            source: source @ (SourceKind::Gog | SourceKind::Epic | SourceKind::Amazon | SourceKind::Itch),
            key,
        }) = AppId::parse(&app.id)
        else {
            continue;
        };
        found.push(Copy {
            installed: app.path.as_deref().is_some_and(|path| Path::new(path).exists()),
            played: app.played,
            last: app.last_played,
            ..Copy::new(source, key, &app.name)
        });
    }
    // Flathub: what is installed.
    for (id, name, picture) in flathub::installed_games(places.flatpak_roots) {
        let known = places.library.iter().find(|app| app.id.eq_ignore_ascii_case(&format!("flathub:{id}")));
        found.push(Copy {
            installed: true,
            icon: picture.map(|path| path.display().to_string()).unwrap_or_default(),
            played: known.map_or(0, |app| app.played),
            last: known.map_or(0, |app| app.last_played),
            ..Copy::new(SourceKind::Flathub, id, name)
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_of_epic_amazon_and_itch_are_listed_owned_and_installed() {
        let game = |key: &str, title: &str| crumpet_fetch::account::EpicGame {
            app: title.into(),
            namespace: key.into(),
            title: title.into(),
            ..Default::default()
        };
        let epic = EpicAccount { name: "Ada".into(), owned: vec![game("0a1b", "Tidewater"), game("bb22", "Orchard")] };
        let reef =
            crumpet_fetch::account::AmazonGame { key: "0c-1".into(), title: "Reef".into(), ..Default::default() };
        let amazon = AmazonAccount { name: "Ada".into(), owned: vec![reef] };
        // (itch.io sells more than games. Its Tidewater may be another than Epic's.)
        let theirs = |key: &str, title: &str, kind: &str| crumpet_fetch::account::ItchGame {
            key: key.into(),
            title: title.into(),
            kind: kind.into(),
            ..Default::default()
        };
        let itch = ItchAccount {
            name: "Ada".into(),
            owned: vec![
                theirs("tarn/tidewater", "Tidewater", "game"),
                theirs("tarn/moss", "Moss", ""),
                theirs("tarn/brushes", "Brushes", "assets"),
            ],
        };
        let nowhere = Path::new("/nowhere");
        let known = AppId::new(SourceKind::Epic, "0a1b");
        let known = crumpet_fetch::model::AppSummary::new(known, "Tidewater".to_string());
        let mut here = InstalledApp::new(&known, "1.2", "Epic download", "", 1);
        here.played = 60;
        here.path = Some(std::env::temp_dir().display().to_string());
        let places = Places {
            steam: None,
            gog: None,
            epic: Some(&epic),
            amazon: Some(&amazon),
            itch: Some(&itch),
            library: &[here],
            flatpak_roots: &[],
            steam_roots: &[],
            steam_libraries: &[],
            steam_played: nowhere,
            cache: nowhere,
        };
        let games = joined(copies(&places, &Stores::default(), &|| false));
        let said: Vec<_> = games.iter().map(|g| (g.name(), g.installed(), g.played())).collect();
        assert_eq!(said.len(), 5, "{said:?}");
        assert!(said.contains(&("Reef", false, 0)) && said.contains(&("Moss", false, 0)), "{said:?}");
        assert!(said.contains(&("Tidewater", false, 0)), "a game of itch.io's is not one of the same name: {said:?}");
        assert!(said.contains(&("Tidewater", true, 60)) && said.contains(&("Orchard", false, 0)), "{said:?}");
    }
    use crumpet_fetch::error::{Error, Result};
    use crumpet_fetch::games::joined;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Steam and GOG, answering about one game each, and counting what they are asked.
    #[derive(Default)]
    struct Stores(AtomicUsize);
    impl Http for Stores {
        fn get(&self, url: &str) -> Result<String> {
            self.0.fetch_add(1, Ordering::SeqCst);
            match url {
                url if url.starts_with("https://api.steampowered.com/") => Ok(r#"{"response":{"store_items":[
                    {"appid":620,"success":1,"visible":true,"name":"Glasswing","type":0,"categories":{"supported_player_categoryids":[2,38]}},
                    {"appid":431,"success":1,"visible":true,"name":"Wall Paints","type":6}]}}"#
                    .into()),
                url if url.starts_with("https://api.gog.com/") => {
                    Ok(r#"[{"id":9,"title":"Glasswing: Definitive Edition","game_type":"game","images":{"logo2x":"//images-1.gog-statics.com/a.jpg"}}]"#.into())
                }
                _ => Err(Error::NotFound(url.into())),
            }
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::NotFound(url.into()))
        }
    }

    #[test]
    fn games_owned_and_installed_everywhere_are_one_list() {
        let root = std::env::temp_dir().join(format!("crumpet-my-games-{}", std::process::id()));
        let steamapps = root.join("steam/steamapps");
        std::fs::create_dir_all(&steamapps).unwrap();
        for (id, name) in [("620", "Glasswing"), ("431", "Wall Paints")] {
            let manifest = format!("\"AppState\"\n{{\n\"name\"\t\"{name}\"\n\"StateFlags\"\t\"4\"\n}}\n");
            std::fs::write(steamapps.join(format!("appmanifest_{id}.acf")), manifest).unwrap();
        }
        let steam = SteamAccount { steamid: "1".into(), owned: vec![620], ..Default::default() };
        let gog = GogAccount { user: "2".into(), owned: vec![9] };
        let libraries = [steamapps];
        let places = Places {
            steam: Some(&steam),
            gog: Some(&gog),
            epic: None,
            amazon: None,
            itch: None,
            library: &[],
            flatpak_roots: &[],
            steam_roots: &[],
            steam_libraries: &libraries,
            steam_played: &root.join("steam-played.json"),
            cache: &root.join("cache"),
        };
        steam_played::keep(places.steam_played, &[(620, 90, 1_000)]).unwrap();
        let stores = Stores::default();
        // Before anything is asked: what the device itself knows.
        let at_once = joined(copies(&places, &stores, &|| false));
        assert_eq!(stores.0.load(Ordering::SeqCst), 0);
        assert!(at_once.iter().any(|game| game.name() == "Glasswing" && game.installed()));
        let games = joined(copies(&places, &stores, &|| true));
        assert_eq!(games.len(), 1, "the program is no game, and both stores' copies are one: {games:?}");
        assert_eq!((games[0].copies.len(), games[0].first().id.to_string().as_str()), (2, "steam:620"));
        assert!(games[0].players().together && games[0].installed());
        assert_eq!((games[0].played(), games[0].last()), (90 * 60, 1_000));
        // Known from then on without asking.
        let asked = stores.0.load(Ordering::SeqCst);
        assert_eq!(joined(copies(&places, &stores, &|| true)).len(), 1);
        assert_eq!(stores.0.load(Ordering::SeqCst), asked);
        // Signed out: nothing of the account is left in the cache.
        forget(places.cache, SourceKind::Steam);
        forget(places.cache, SourceKind::Gog);
        assert_eq!(std::fs::read_dir(places.cache).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }
}
