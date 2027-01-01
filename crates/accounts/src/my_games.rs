//! Every game the person has, asked of each place they have games at.
//!
//! What an account owns is known from signing in to it; what it is called is asked of
//! the store once and kept; what is installed, and how long it was played, is read on
//! the device. `crumpet_fetch::games` makes one list of it.
//!
//! [`everything_here`] is all of it for a client's library: the stores' games, the person's
//! own console games and those of other launchers, by the switches and Family mode.

use crate::steam_played;
use crumpet_fetch::account::{EpicAccount, GogAccount, ItchAccount, SteamAccount};
use crumpet_fetch::catalog::Catalog;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::elsewhere::{self, Launcher};
use crumpet_fetch::games::{joined, Copy, Game};
use crumpet_fetch::http::Http;
use crumpet_fetch::library::{InstalledApp, Library};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::retro::{self, kept::Kept, retroarch::RetroArch, starts::Here};
use crumpet_fetch::source::{flathub, steam};
use crumpet_fetch::{gog_titles, parental, steam_titles};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Where games may be, on this device and in the person's accounts.
pub struct Places<'a> {
    pub steam: Option<&'a SteamAccount>,
    pub gog: Option<&'a GogAccount>,
    pub epic: Option<&'a EpicAccount>,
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
    /// The folders the person keeps their own console games in (`retro::kept`), and
    /// RetroArch, where it is here, for its pictures and how long it was played.
    /// [`everything`] looks at these; [`copies`] does not.
    pub own: &'a [PathBuf],
    pub retroarch: Option<&'a RetroArch>,
    /// Where other launchers keep what they know; None not to look. As `own`.
    pub elsewhere: Option<&'a elsewhere::Places>,
}

/// The files in the cache folder that hold what an account owns, by name.
const STEAM: &str = "steam-owned.json";
const GOG: &str = "gog-owned.json";
/// Of itch.io's games that comes with the sign-in. Kept is which of them are for adults.
const ITCH: &str = "itch-for-adults.json";
/// How many of them are asked about each time: a bundle can hold more than a thousand.
const ITCH_ASKED: usize = 240;

/// The person signed out of this store: what its account owns is no longer kept here.
pub fn forget(cache: &Path, store: SourceKind) {
    let file = match store {
        SourceKind::Steam => STEAM,
        SourceKind::Gog => GOG,
        SourceKind::Itch => ITCH,
        _ => return,
    };
    let _ = std::fs::remove_file(cache.join(file));
}

/// Every copy of every game at those places, for `games::joined`. The stores are asked
/// for the names not known yet for as long as `going` says to: with one that says no at
/// once, nothing is asked and what is known already comes back straight away.
pub fn copies(places: &Places, http: &dyn Http, going: &dyn Fn() -> bool) -> Vec<Copy> {
    of_stores(places, http, &|_| going())
}

/// The whole library of games, as [`everything`] gives it.
#[derive(Debug, Clone, Default)]
pub struct Everything {
    /// Each game once, with its copies: the installed one first. A copy says what it is by
    /// its source and `Copy::through`, and who updates it by `Copy::kept_by`.
    pub games: Vec<Game>,
    /// The person's own console games as they were found. A copy whose source is `Retro` is
    /// the one here whose path is its id's key: `starts::Here::start` is given that. Also
    /// the files no system is known of, and the folders that are not there.
    pub own: retro::Shelf,
    /// The launchers whose games may be missing, since a file of theirs could not be read.
    pub unread: Vec<(Launcher, PathBuf)>,
}

/// Every game the person has, wherever it is from: owned at a store, installed, one of their
/// own console games, or in another launcher.
///
/// It goes by the switches (`Catalog::disabled`). A store that is off is asked nothing, and
/// what is only owned there is left out; what is installed from it stays, as in every list of
/// installed apps. The person's own games and those of other launchers go as a whole.
///
/// In Family mode (`Catalog::parental`) a game is left out that is known to be for adults: by
/// what its source said when it was installed, by what is known of a console's game, or by its
/// name. A game owned at itch.io and not installed is left out until its page was asked and says
/// nothing of the kind, as in itch.io's own lists: that is asked with `going`, some of them each
/// time, and kept. With an age chosen, what is not installed and comes from where nobody says for
/// whom it is is left out altogether. What the other stores rate is not known here: a game's page
/// still goes by it.
///
/// Reads many files, and with `going` asks the stores for names: call it away from the thread
/// that draws. (First with a `going` that says no at once, for what is known already.)
pub fn everything(places: &Places, catalog: &Catalog, going: &dyn Fn() -> bool) -> Everything {
    let Found { copies, own, unread } = found(places, catalog, going);
    let mut all = Everything { games: joined(copies), own, unread };
    if catalog.parental.family_mode {
        for_the_family(&mut all, places, catalog, going);
    }
    all
}

/// Every copy of them, before one game is made of those that are the same.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub copies: Vec<Copy>,
    /// As in [`Everything`].
    pub own: retro::Shelf,
    pub unread: Vec<(Launcher, PathBuf)>,
}

/// What [`everything`] makes its list of, by the switches and not by Family mode: for a client
/// that adds what it alone knows, asks the stores themselves what is for adults, or shows
/// those games once the PIN is given.
pub fn found(places: &Places, catalog: &Catalog, going: &dyn Fn() -> bool) -> Found {
    found_with(places, catalog, None, going)
}

/// `own` is what their folders held, where they were read just now.
fn found_with(places: &Places, catalog: &Catalog, own: Option<retro::Shelf>, going: &dyn Fn() -> bool) -> Found {
    let off = |source: SourceKind| catalog.disabled.contains(&source);
    let made_up = catalog.is_made_up();
    // (Nothing of this device is shown in the demo.)
    let nowhere = Places { flatpak_roots: &[], steam_roots: &[], steam_libraries: &[], ..*places };
    let places = if made_up { &nowhere } else { places };
    let mut found = of_stores(places, catalog.http().as_ref(), &|store| !off(store) && going());
    found.retain(|copy| copy.installed || !off(copy.id.source));
    let own = match () {
        _ if off(SourceKind::Retro) => retro::Shelf::default(),
        _ if made_up => crumpet_fetch::demo::games::own_games(),
        _ => own.unwrap_or_else(|| retro::look_at_all(places.own)),
    };
    found.extend(retro::copies(&own, places.retroarch.filter(|_| !made_up)));
    let theirs = places.elsewhere.map(|places| catalog.games_elsewhere(places)).unwrap_or_default();
    found.extend(theirs.copies);
    Found { copies: found, own, unread: theirs.unread }
}

/// Which of these games at itch.io are not for adults, by their pages: what is known already,
/// and what is learnt now for as long as `going` says to.
fn harmless_at_itch(asked: &[AppId], cache: &Path, catalog: &Catalog, going: &dyn Fn() -> bool) -> HashSet<AppId> {
    const AT_ONCE: usize = 8;
    let kept = cache.join(ITCH);
    let read = std::fs::read_to_string(&kept).ok();
    let mut known: HashMap<String, bool> = read.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let open: Vec<&AppId> = asked.iter().filter(|id| !known.contains_key(&id.key)).take(ITCH_ASKED).collect();
    let mut learnt = false;
    for some in open.chunks(AT_ONCE) {
        if !going() {
            break;
        }
        let said: Vec<(&AppId, Option<bool>)> = std::thread::scope(|scope| {
            let each: Vec<_> = some.iter().map(|id| (*id, scope.spawn(|| catalog.page_is_for_adults(id)))).collect();
            each.into_iter().map(|(id, one)| (id, one.join().unwrap_or_default())).collect()
        });
        // (No network: the next would wait as long.)
        if said.iter().all(|(_, adult)| adult.is_none()) {
            break;
        }
        known.extend(said.into_iter().filter_map(|(id, adult)| Some((id.key.clone(), adult?))));
        learnt = true;
    }
    // Not once told to stop: signed out meanwhile, nothing of the account is to be kept. And only
    // what the account has now, where only the person can read it.
    known.retain(|key, _| asked.iter().any(|id| id.key == *key));
    if learnt && going() && !catalog.is_made_up() {
        if let Ok(text) = serde_json::to_string(&known) {
            let _ = crumpet_fetch::library::write_private(&kept, text.as_bytes());
        }
    }
    asked.iter().filter(|id| known.get(&id.key) == Some(&false)).cloned().collect()
}

/// Leaves out what is known to be for adults, or, with an age chosen, for nobody knows whom.
fn for_the_family(all: &mut Everything, places: &Places, catalog: &Catalog, going: &dyn Fn() -> bool) {
    let library = places.library;
    let by_name = |name: &str| parental::speaks_of_adult_things([name]);
    let said: HashSet<String> = library.iter().filter(|app| app.adult).map(|app| app.id.to_lowercase()).collect();
    all.own.games.retain(|game| !by_name(&game.name) && !catalog.facts_of(game).is_some_and(|facts| facts.adult));
    all.own.unknown.retain(|file| !file.file_name().is_some_and(|name| by_name(&name.to_string_lossy())));
    let own: HashSet<String> = all.own.games.iter().map(|game| game.path.display().to_string()).collect();
    let adult = |copy: &Copy| {
        let own_and_gone = copy.id.source == SourceKind::Retro && !own.contains(&copy.id.key);
        own_and_gone || by_name(&copy.name) || said.contains(&copy.id.to_string().to_lowercase())
    };
    all.games.retain_mut(|game| {
        if game.copies.iter().any(adult) {
            return false;
        }
        game.copies.retain(|copy| copy.installed || !catalog.parental.nobody_vouches_for(&copy.id));
        !game.copies.is_empty()
    });
    let only_owned = |copy: &Copy| !copy.installed && copy.id.source == SourceKind::Itch;
    let owned = all.games.iter().flat_map(|game| &game.copies).filter(|copy| only_owned(copy));
    let owned: Vec<AppId> = owned.map(|copy| copy.id.clone()).collect();
    let harmless = harmless_at_itch(&owned, places.cache, catalog, going);
    all.games.retain_mut(|game| {
        game.copies.retain(|copy| !only_owned(copy) || harmless.contains(&copy.id));
        !game.copies.is_empty()
    });
}

/// [`everything`] on this device: where the stores and launchers keep things is looked up
/// here. `kept` is what the person chose for their own games, and `here` what plays them
/// (`Catalog::players`), which a client has to start them with anyway.
pub fn everything_here(
    catalog: &Catalog,
    dirs: &Dirs,
    library: &Library,
    kept: &Kept,
    here: &Here,
    going: &dyn Fn() -> bool,
) -> Everything {
    with_places_here(catalog, dirs, library, kept, here, |places| everything(places, catalog, going))
}

/// [`found`] on this device, likewise. `own` is what the folders of `kept` held, for a client
/// that asks twice, first without the stores: a slow drive is then read once.
pub fn found_here(
    catalog: &Catalog,
    dirs: &Dirs,
    library: &Library,
    (kept, own): (&Kept, Option<retro::Shelf>),
    here: &Here,
    going: &dyn Fn() -> bool,
) -> Found {
    with_places_here(catalog, dirs, library, kept, here, |places| found_with(places, catalog, own, going))
}

fn with_places_here<T>(
    catalog: &Catalog,
    dirs: &Dirs,
    library: &Library,
    kept: &Kept,
    here: &Here,
    then: impl FnOnce(&Places) -> T,
) -> T {
    let roots = steam::roots(catalog.platform.os);
    let steamid = library.steam.as_ref().map(|account| account.steamid.clone()).filter(|id| !id.is_empty());
    let installed = library.library.iter().filter_map(|app| app.path.as_ref()).map(PathBuf::from).collect();
    let theirs = elsewhere::offered_on(catalog.platform.os).then(|| elsewhere::Places {
        steamid,
        own: installed,
        ..elsewhere::Places::here(dirs)
    });
    let places = Places {
        steam: library.steam.as_ref(),
        gog: library.gog.as_ref(),
        epic: library.epic.as_ref(),
        itch: library.itch.as_ref(),
        library: &library.library,
        flatpak_roots: &dirs.flatpak_roots,
        steam_libraries: &steam::libraries_of(&roots),
        steam_roots: &roots,
        steam_played: &steam_played::file(&dirs.config),
        cache: &dirs.cache,
        own: &kept.folders,
        retroarch: here.retroarch.as_ref(),
        elsewhere: theirs.as_ref(),
    };
    then(&places)
}

/// The stores' copies, for [`copies`]: `going` is asked for each store.
fn of_stores(places: &Places, http: &dyn Http, going: &dyn Fn(SourceKind) -> bool) -> Vec<Copy> {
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
    let titles = steam_titles::of(http, &places.cache.join(STEAM), &asked, &|| going(SourceKind::Steam));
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
    // itch.io: the same, but for the tools, drawings and books it sells beside games.
    for game in places.itch.map(|itch| itch.owned.as_slice()).unwrap_or_default().iter().filter(|game| game.is_game()) {
        found.push(Copy { icon: game.cover.clone(), ..Copy::new(SourceKind::Itch, &game.key, &game.title) });
    }
    // GOG: what is owned. Then what Crumpet put on this device.
    if let Some(gog) = places.gog {
        let titles = gog_titles::of(http, &places.cache.join(GOG), &gog.owned, &|| going(SourceKind::Gog));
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
        // Amazon is not asked what an account owns: what is on the device counts.
        let reef = crumpet_fetch::model::AppSummary::new(AppId::new(SourceKind::Amazon, "0c-1"), "Reef".to_string());
        let mut reef = InstalledApp::new(&reef, "latest", "", "", 1);
        reef.path = here.path.clone();
        let places = Places {
            steam: None,
            gog: None,
            epic: Some(&epic),
            itch: Some(&itch),
            library: &[here, reef],
            flatpak_roots: &[],
            steam_roots: &[],
            steam_libraries: &[],
            steam_played: nowhere,
            cache: nowhere,
            own: &[],
            retroarch: None,
            elsewhere: None,
        };
        let games = joined(copies(&places, &Stores::default(), &|| false));
        let said: Vec<_> = games.iter().map(|g| (g.name(), g.installed(), g.played())).collect();
        assert_eq!(said.len(), 5, "{said:?}");
        assert!(said.contains(&("Reef", true, 0)) && said.contains(&("Moss", false, 0)), "{said:?}");
        assert!(said.contains(&("Tidewater", false, 0)), "a game of itch.io's is not one of the same name: {said:?}");
        assert!(said.contains(&("Tidewater", true, 60)) && said.contains(&("Orchard", false, 0)), "{said:?}");
    }
    use crumpet_fetch::error::{Error, Result};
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
                // One of itch.io's games: what its page says of it.
                "https://a.itch.io/moss/data.json" => Ok(r#"{"id":5,"title":"Moss","tags":["cozy"]}"#.into()),
                "https://a.itch.io/ember/data.json" => Ok(r#"{"id":6,"title":"Ember","tags":["adult"]}"#.into()),
                "https://a.itch.io/dune/data.json" => Err(Error::Status { code: 503, url: url.into() }),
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
            itch: None,
            library: &[],
            flatpak_roots: &[],
            steam_roots: &[],
            steam_libraries: &libraries,
            steam_played: &root.join("steam-played.json"),
            cache: &root.join("cache"),
            own: &[],
            retroarch: None,
            elsewhere: None,
        };
        steam_played::keep(places.steam_played, &[(620, 90, 1_600_000_000)]).unwrap();
        let stores = Stores::default();
        // Before anything is asked: what the device itself knows.
        let at_once = joined(copies(&places, &stores, &|| false));
        assert_eq!(stores.0.load(Ordering::SeqCst), 0);
        assert!(at_once.iter().any(|game| game.name() == "Glasswing" && game.installed()));
        let games = joined(copies(&places, &stores, &|| true));
        assert_eq!(games.len(), 1, "the program is no game, and both stores' copies are one: {games:?}");
        assert_eq!((games[0].copies.len(), games[0].first().id.to_string().as_str()), (2, "steam:620"));
        assert!(games[0].players().together && games[0].installed());
        assert_eq!((games[0].played(), games[0].last()), (90 * 60, 1_600_000_000));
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

    use crumpet_fetch::parental::Policy;
    use crumpet_fetch::platform::Platform;

    /// A folder of one's own console games, an itch.io account and what Crumpet installed.
    struct Home {
        root: PathBuf,
        own: Vec<PathBuf>,
        itch: ItchAccount,
        epic: EpicAccount,
        steam: SteamAccount,
        library: Vec<InstalledApp>,
    }

    impl Home {
        fn new(word: &str) -> Home {
            let root = std::env::temp_dir().join(format!("crumpet-everything-{word}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("own/snes")).unwrap();
            for name in ["Lantern Reach.sfc", "Hentai Nights.sfc"] {
                std::fs::write(root.join("own/snes").join(name), "x").unwrap();
            }
            let itch = |key: &str, title: &str| crumpet_fetch::account::ItchGame {
                key: key.into(),
                title: title.into(),
                ..Default::default()
            };
            let epic = |key: &str, title: &str| crumpet_fetch::account::EpicGame {
                app: title.into(),
                namespace: key.into(),
                title: title.into(),
                ..Default::default()
            };
            let installed = |id: &str, name: &str, adult: bool| {
                let id = AppId::parse(id).unwrap();
                let mut app = InstalledApp::new(
                    &crumpet_fetch::model::AppSummary::new(id, name.to_string()),
                    "latest",
                    "",
                    "",
                    1,
                );
                (app.path, app.adult) = (Some(root.display().to_string()), adult);
                app
            };
            let library =
                vec![installed("itch:quill/kite", "Kite", false), installed("epic:cc33", "Velvet Room", true)];
            Home {
                own: vec![root.join("own")],
                itch: ItchAccount {
                    name: "Ada".into(),
                    owned: vec![itch("quill/kite", "Kite"), itch("a/moss", "Moss")],
                },
                epic: EpicAccount { name: "Ada".into(), owned: vec![epic("bb22", "Orchard")] },
                steam: SteamAccount { steamid: "1".into(), owned: vec![620], ..Default::default() },
                library,
                root,
            }
        }

        fn names(&self, catalog: &Catalog, going: bool) -> Vec<String> {
            let games = self.everything(catalog, going).games;
            games.iter().map(|game| game.name().to_string()).collect()
        }

        fn everything(&self, catalog: &Catalog, going: bool) -> Everything {
            self.with_places(|places| everything(places, catalog, &|| going))
        }

        fn with_places<T>(&self, then: impl FnOnce(&Places) -> T) -> T {
            let places = Places {
                steam: Some(&self.steam),
                gog: None,
                epic: Some(&self.epic),
                itch: Some(&self.itch),
                library: &self.library,
                flatpak_roots: &[],
                steam_roots: &[],
                steam_libraries: &[],
                steam_played: &self.root.join("steam-played.json"),
                cache: &self.root.join("cache"),
                own: &self.own,
                retroarch: None,
                elsewhere: None,
            };
            then(&places)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn catalog(stores: std::sync::Arc<Stores>) -> Catalog {
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let itch = crumpet_fetch::source::itch::Itch::new(stores.clone(), &platform);
        Catalog::with_sources(platform, stores, vec![std::sync::Arc::new(itch)], Default::default())
    }

    #[test]
    fn a_switched_off_store_is_not_asked_and_only_what_is_installed_stays() {
        let home = Home::new("switches");
        let stores = std::sync::Arc::new(Stores::default());
        let mut catalog = catalog(stores.clone());
        catalog.disabled = vec![SourceKind::Steam, SourceKind::Itch, SourceKind::Retro];
        assert_eq!(home.names(&catalog, true), ["Kite", "Orchard", "Velvet Room"]);
        assert_eq!(stores.0.load(Ordering::SeqCst), 0, "Steam is off");
        assert!(home.everything(&catalog, true).own.games.is_empty());
        catalog.disabled.clear();
        let all = ["Glasswing", "Hentai Nights", "Kite", "Lantern Reach", "Moss", "Orchard", "Velvet Room"];
        assert_eq!(home.names(&catalog, true), all);
        assert!(stores.0.load(Ordering::SeqCst) > 0);
    }

    #[test]
    fn family_mode_leaves_out_what_is_known_to_be_for_adults() {
        let home = Home::new("family");
        // (What is known of the first says it is for adults, which its name does not.)
        for name in ["snes/Super Big 2.sfc", "Hentai Quest.iso", "Anything.iso"] {
            std::fs::write(home.root.join("own").join(name), "x").unwrap();
        }
        let mut catalog = catalog(Default::default());
        let own = home.everything(&catalog, true).own;
        assert_eq!((own.games.len(), own.unknown.len()), (3, 2));
        catalog.parental = Policy { family_mode: true, ..Policy::default() };
        assert_eq!(home.names(&catalog, true), ["Glasswing", "Kite", "Lantern Reach", "Moss", "Orchard"]);
        let own = home.everything(&catalog, true).own;
        assert_eq!((own.games.len(), own.unknown), (1, vec![home.root.join("own/Anything.iso")]));
        // A client that finds out for itself, or covers them, has them all.
        let all = home.with_places(|places| found(places, &catalog, &|| true));
        assert_eq!((joined(all.copies).len(), all.own.games.len()), (8, 3));
        // Nobody says for whom Moss is. Kite is here already.
        catalog.parental.up_to_age = Some(12);
        assert_eq!(home.names(&catalog, true), ["Glasswing", "Kite", "Lantern Reach", "Orchard"]);
    }

    /// As in itch.io's own lists: only once its page was read is one known not to be.
    #[test]
    fn family_mode_shows_what_is_owned_at_itch_once_its_page_says_nothing_of_adults() {
        let mut home = Home::new("family-itch");
        for (key, title) in [("a/ember", "Ember"), ("a/dune", "Dune"), ("a/gone", "Gone")] {
            let one = crumpet_fetch::account::ItchGame { key: key.into(), title: title.into(), ..Default::default() };
            home.itch.owned.push(one);
        }
        let stores = std::sync::Arc::new(Stores::default());
        let mut catalog = catalog(stores.clone());
        catalog.disabled = vec![SourceKind::Steam, SourceKind::Epic, SourceKind::Retro];
        assert_eq!(home.names(&catalog, false), ["Dune", "Ember", "Gone", "Kite", "Moss", "Velvet Room"]);
        catalog.parental = Policy { family_mode: true, ..Policy::default() };
        assert_eq!(home.names(&catalog, false), ["Kite"], "nobody was asked yet");
        // (Dune's did not answer now, and Gone's is no more.)
        assert_eq!(home.names(&catalog, true), ["Kite", "Moss"]);
        // Kept, and only what did not answer is asked for again.
        assert_eq!(home.names(&catalog, false), ["Kite", "Moss"]);
        let asked = stores.0.load(Ordering::SeqCst);
        assert_eq!(home.names(&catalog, true), ["Kite", "Moss"]);
        assert_eq!(stores.0.load(Ordering::SeqCst), asked + 1);
        // One that is here stays, whatever its page says: it is updated and removed there.
        let ember = AppId::new(SourceKind::Itch, "a/ember");
        let ember = crumpet_fetch::model::AppSummary::new(ember, "Ember".to_string());
        let mut ember = InstalledApp::new(&ember, "latest", "", "", 1);
        ember.path = Some(home.root.display().to_string());
        home.library.push(ember);
        assert_eq!(home.names(&catalog, false), ["Ember", "Kite", "Moss"]);
        forget(&home.root.join("cache"), SourceKind::Itch);
        assert_eq!(home.names(&catalog, false), ["Ember", "Kite"], "signed out, nothing of the account is kept");
    }

    /// The demo's own, and nothing of the folders, programs and Steam that are here.
    #[test]
    fn the_demo_has_a_library_of_made_up_games_only() {
        let home = Home::new("demo");
        let mut catalog = Catalog::demo(Platform::preset("linux-x64-debian").unwrap());
        let dirs =
            Dirs { config: home.root.join("config"), cache: home.root.join("cache"), ..Dirs::for_current_user() };
        let library = Library { itch: Some(crumpet_fetch::demo::games::itch_account()), ..Library::default() };
        let mut kept = Kept::default();
        kept.add(&home.own[0]);
        let here = catalog.players(&dirs);
        let names = |catalog: &Catalog| -> Vec<String> {
            let all = everything_here(catalog, &dirs, &library, &kept, &here, &|| true);
            all.games.iter().map(|game| game.name().to_string()).collect()
        };
        let own = ["Brass Meridian", "Cellar of Clocks", "Lantern Reach", "Saltglass Harbour", "Tin Orchard"];
        let mut all: Vec<&str> =
            own.into_iter().chain(["Copperfin", "Night Post", "The Ninth Ferry", "Windmill Line"]).collect();
        all.sort_by_key(|name| name.trim_start_matches("The "));
        assert_eq!(names(&catalog), all);
        catalog.disabled = vec![SourceKind::Elsewhere, SourceKind::Itch];
        assert_eq!(names(&catalog), own);
    }
}
