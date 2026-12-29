//! The real stores, asked for real. Run by hand, or every day by the canary
//! (`.github/workflows/canary.yml`), which opens an issue when one fails: a store that
//! changes what it answers otherwise breaks Crumpet Market quietly, for everyone, while every
//! other test (which never touches the network) still passes.
//!
//!     cargo test -p crumpet-fetch --test live -- --ignored
//!
//! Each asks one store a search a person would make and checks that the answer holds
//! what Crumpet Market reads from it: the app looked for, with a name and something said of it.
#![cfg(feature = "net")]

use crumpet_fetch::http::{Http, NetHttp};
use crumpet_fetch::source::Source;
use crumpet_fetch::Platform;
use std::sync::Arc;

fn net() -> Arc<dyn Http> {
    // Signed in where the canary runs, so GitHub's allowance is not what fails.
    Arc::new(NetHttp::new(std::env::var("GITHUB_TOKEN").ok().filter(|t| !t.is_empty())))
}

fn linux() -> Platform {
    Platform::preset("linux-x64-arch").unwrap()
}

/// The store finds `wanted` among what it answers `query` with, every result named.
fn finds(source: &dyn Source, query: &str, wanted: &str) {
    let found =
        source.search(query, 20).unwrap_or_else(|e| panic!("{:?}: searching for {query:?}: {e}", source.kind()));
    assert!(!found.is_empty(), "{:?}: nothing for {query:?}", source.kind());
    assert!(found.iter().all(|app| !app.name.trim().is_empty()), "{:?}: a result without a name", source.kind());
    let hit = found.iter().find(|app| app.name.to_lowercase().contains(wanted));
    let names: Vec<&str> = found.iter().map(|app| app.name.as_str()).collect();
    let hit = hit.unwrap_or_else(|| panic!("{:?}: no {wanted:?} for {query:?} in {names:?}", source.kind()));
    // Its own page can be read too.
    let page =
        source.summary(&hit.id.key).unwrap_or_else(|e| panic!("{:?}: the page of {}: {e}", source.kind(), hit.id));
    assert!(!page.name.trim().is_empty(), "{:?}: {} has no name on its page", source.kind(), hit.id);
}

#[test]
#[ignore]
fn live_flathub() {
    finds(&crumpet_fetch::source::flathub::Flathub::new(net(), Vec::new()), "firefox", "firefox");
}

#[test]
#[ignore]
fn live_github() {
    finds(&crumpet_fetch::source::github::GitHub::new(net()), "ripgrep", "ripgrep");
}

#[test]
#[ignore]
fn live_aur() {
    finds(&crumpet_fetch::source::aur::Aur::new(net()), "yay", "yay");
}

#[test]
#[ignore]
fn live_snap() {
    finds(&crumpet_fetch::source::snap::SnapStore::new(net()), "firefox", "firefox");
}

#[test]
#[ignore]
fn live_fdroid() {
    finds(&crumpet_fetch::source::fdroid::FDroid::new(net()), "newpipe", "newpipe");
}

#[test]
#[ignore]
fn live_homebrew() {
    let mac = Platform::preset("macos-arm64").unwrap();
    finds(&crumpet_fetch::source::homebrew::Homebrew::new(net(), &mac), "firefox", "firefox");
}

#[test]
#[ignore]
fn live_steam() {
    finds(&crumpet_fetch::source::steam::Steam::new(net(), &linux()), "portal 2", "portal");
}

#[test]
#[ignore]
fn live_gog() {
    finds(&crumpet_fetch::source::gog::Gog::new(net(), &linux()), "witcher", "witcher");
}

/// Epic's shop, which is not documented: a game, its page, its lists and what it gives away.
#[test]
#[ignore]
fn live_epic() {
    let epic = crumpet_fetch::source::epic::Epic::new(net(), &linux());
    finds(&epic, "witcher", "witcher");
    let hit = epic.search("the witcher 3", 5).unwrap().remove(0);
    let page = epic.summary(&hit.id.key).unwrap();
    println!("{page:?}\n{:?}\n{:?}", epic.standing(&hit.id.key, "en"), epic.page_art(&hit.id.key));
    assert!(page.price.is_some() && page.game_kind.is_some() && !epic.pictures(&hit.id.key).is_empty());
    assert!(epic.about(&hit.id.key).unwrap().is_some() && !epic.releases(&hit.id.key).unwrap()[0].assets.is_empty());
    for shelf in epic.shelves() {
        let (apps, _) = epic.shelf(shelf.key, 1).unwrap().unwrap_or_else(|| panic!("nothing in {}", shelf.key));
        println!(
            "{}: {} games, {:?}",
            shelf.title,
            apps.len(),
            apps.iter().take(3).map(|a| (&a.name, &a.price)).collect::<Vec<_>>()
        );
        assert!(apps.len() >= 10, "{}", shelf.title);
    }
    let free = epic.collections(5);
    println!(
        "{:?}",
        free.iter().flat_map(|(_, apps)| apps).map(|a| (&a.name, &a.price, &a.discount)).collect::<Vec<_>>()
    );
    assert!(free.iter().all(|(_, apps)| apps.iter().all(|app| app.price.as_deref() == Some("Free"))));
}

/// Microsoft's lists of Game Pass, which are not documented either: the games in the cloud,
/// and each list still at the number it has here.
#[test]
#[ignore]
fn live_xbox_cloud() {
    use crumpet_fetch::gamepass::{listed, List};
    let cloud = crumpet_fetch::source::xcloud::XboxCloud::new(net(), &linux());
    let web = net();
    for list in [List::Pc, List::PcNew, List::Cloud, List::XboxNew] {
        assert!(!listed(&*web, list, "US").unwrap().is_empty(), "{list:?}");
    }
    finds(&cloud, "halo", "halo");
}

/// The launchers' games: the list comes with Crumpet Fetch, so this asks for Steam's part.
#[test]
#[ignore]
fn live_launchers() {
    finds(&crumpet_fetch::source::launchers::Launchers::new(net(), &linux()), "far cry 6", "far cry");
}

#[test]
#[ignore]
fn live_mac_app_store() {
    finds(&crumpet_fetch::source::appstore::MacAppStore::new(net()), "pages", "pages");
}

#[test]
#[ignore]
fn live_microsoft_store() {
    finds(&crumpet_fetch::source::msstore::MicrosoftStore::new(net()), "whatsapp", "whatsapp");
}

/// The pictures for the top of a game's page are where Steam and GOG say, and arrive.
/// The most sold games are asked for: some of them are always new ones, whose pictures
/// are at no address that could be guessed.
#[test]
#[ignore]
fn live_page_art() {
    let http = net();
    let arrives = |url: &str| {
        let to = std::env::temp_dir().join(format!("crumpet-art-{}", std::process::id()));
        let done = http.download(url, &to, &mut |_, _| true);
        let size = std::fs::metadata(&to).map(|file| file.len()).unwrap_or(0);
        let _ = std::fs::remove_file(&to);
        done.is_ok() && size > 5_000
    };
    let steam = crumpet_fetch::source::steam::Steam::new(net(), &linux());
    let gog = crumpet_fetch::source::gog::Gog::new(net(), &linux());
    for store in [&steam as &dyn Source, &gog] {
        let games = store.browse("games", None, 20).map(|found| found.apps).unwrap_or_default();
        assert!(games.len() >= 10, "{} games listed", games.len());
        let missing: Vec<String> = games
            .iter()
            .filter(|game| {
                let art = store.page_art(&game.id.key);
                !art.hero.is_some_and(|url| arrives(&url)) || !art.poster.is_some_and(|url| arrives(&url))
            })
            .map(|game| format!("{} ({})", game.name, game.id))
            .collect();
        println!("{} games asked, without artwork: {missing:?}", games.len());
        // (One or two games in forty have none at all.)
        assert!(missing.len() * 5 <= games.len(), "no artwork for {missing:?}");
    }
}

/// Each store still says what kind of app each is, as Crumpet Market files it.
#[test]
#[ignore]
fn live_categories() {
    use crumpet_fetch::source::Source;
    let kinds = |source: &dyn Source, query: &str, wanted: &str| {
        let found = source.search(query, 10).unwrap_or_else(|e| panic!("{:?}: {e}", source.kind()));
        let hit = found.iter().find(|app| app.name.to_lowercase().contains(wanted)).expect(wanted).clone();
        let page = source.summary(&hit.id.key).unwrap_or_else(|e| panic!("{:?}: {e}", source.kind()));
        (hit, page)
    };
    let (vlc, _) = kinds(&crumpet_fetch::source::flathub::Flathub::new(net(), Vec::new()), "vlc", "vlc");
    assert_eq!(vlc.categories, ["video"], "Flathub's VLC");
    let (_, portal) = kinds(&crumpet_fetch::source::steam::Steam::new(net(), &linux()), "portal 2", "portal");
    assert!(portal.categories.contains(&"games") && portal.game_kind.is_some(), "Steam: {portal:?}");
    let (witcher, _) = kinds(&crumpet_fetch::source::gog::Gog::new(net(), &linux()), "witcher", "witcher: enhanced");
    assert_eq!((witcher.categories.as_slice(), witcher.game_kind), (&["games"][..], Some("rpg")), "GOG");
    let (fortnite, _) = kinds(&crumpet_fetch::source::epic::Epic::new(net(), &linux()), "fortnite", "fortnite");
    assert!(fortnite.categories.contains(&"games") && fortnite.game_kind.is_some(), "Epic: {fortnite:?}");
    let (pages, _) = kinds(&crumpet_fetch::source::appstore::MacAppStore::new(net()), "pages", "pages");
    assert_eq!(pages.categories, ["office"], "Mac App Store's Pages");
    let snap = crumpet_fetch::source::snap::SnapStore::new(net());
    let found = snap.search("vlc", 5).unwrap();
    assert!(!found[0].categories.is_empty(), "Snap: {:?}", found[0].categories);
}

/// Each store still lists a kind of app as Crumpet Market asks for it, and what it lists is
/// filed under that kind.
#[test]
#[ignore]
fn live_category_lists() {
    use crumpet_fetch::source::Source;
    let lists = |source: &dyn Source, key: &str, game: Option<&str>, at_least: usize| {
        let browsed =
            source.browse(key, game, 20).unwrap_or_else(|| panic!("{:?}: nothing for {key} {game:?}", source.kind()));
        assert!(browsed.apps.len() >= at_least, "{:?} {key}: {}", source.kind(), browsed.apps.len());
        assert!(browsed.apps.iter().all(|app| !app.name.is_empty()), "{:?}", source.kind());
        browsed.apps
    };
    let flathub =
        lists(&crumpet_fetch::source::flathub::Flathub::new(net(), Vec::new()), "games", Some("strategy"), 10);
    assert!(flathub.iter().any(|app| app.game_kind == Some("strategy")), "Flathub's strategy games");
    lists(&crumpet_fetch::source::flathub::Flathub::new(net(), Vec::new()), "browsers", None, 5);
    let snap = lists(&crumpet_fetch::source::snap::SnapStore::new(net()), "health", None, 5);
    assert!(snap.iter().all(|app| app.categories.contains(&"health")), "Snap's health apps");
    let steam = lists(&crumpet_fetch::source::steam::Steam::new(net(), &linux()), "games", Some("racing"), 10);
    assert!(steam.iter().all(|app| app.icon_url.is_some()), "Steam's pictures");
    lists(&crumpet_fetch::source::gog::Gog::new(net(), &linux()), "games", Some("rpg"), 10);
    let fdroid = lists(&crumpet_fetch::source::fdroid::FDroid::new(net()), "video", None, 10);
    assert!(
        fdroid.iter().all(|app| app.icon_url.is_some() && app.categories.contains(&"video")),
        "F-Droid's video apps"
    );
    let microsoft = crumpet_fetch::source::msstore::MicrosoftStore::new(net());
    let games = lists(&microsoft, "games", None, 10);
    assert!(games.iter().all(|app| app.categories.contains(&"games")), "the Microsoft Store's games");
    assert!(microsoft.browse("games", Some("racing"), 10).is_none(), "it has no kinds of game to list");
    let play = lists(&crumpet_fetch::source::play::GooglePlay::new(net()), "games", Some("puzzle"), 10);
    assert!(play.iter().all(|app| app.icon_url.is_some()), "Google Play's pictures");
}

/// F-Droid's page still says which processor each build is for: VLC is built once per
/// processor, and an arm64 phone is offered the arm64 build.
#[test]
#[ignore]
fn live_fdroid_builds_per_processor() {
    use crumpet_fetch::source::Source;
    let source = crumpet_fetch::source::fdroid::FDroid::new(net());
    let releases = source.releases("org.videolan.vlc").unwrap();
    assert!(releases[0].assets.len() >= 2, "VLC's builds, one file each: {:?}", releases[0].assets);
    let catalog =
        crumpet_fetch::catalog::Catalog::demo(crumpet_fetch::platform::Platform::preset("android-arm64").unwrap());
    let options = catalog.resolve_release(&releases[0]).options;
    assert!(!options.is_empty(), "something for an arm64 phone");
    assert_eq!(options[0].info.arch, crumpet_fetch::asset::TargetArch::One(crumpet_fetch::platform::Arch::Aarch64));
    eprintln!("offered on arm64: {}", options[0].asset.name);
}

/// Each of the five makers lists official torrents for an x86_64 computer, and each
/// listed one's file is what the maker's list vouches for.
#[test]
#[ignore]
fn the_makers_list_their_own_torrents() {
    let http = net();
    let folder = std::env::temp_dir().join(format!("crumpet-live-official-{}", std::process::id()));
    for maker in crumpet_fetch::official::PUBLISHERS {
        let listed = crumpet_fetch::official::list(http.as_ref(), maker, crumpet_fetch::platform::Arch::X86_64)
            .unwrap_or_else(|e| panic!("{}: {e}", maker.name));
        assert!(!listed.is_empty(), "{}: nothing listed", maker.name);
        let first = &listed[0];
        let torrent = crumpet_fetch::official::read(http.as_ref(), maker, first, &folder)
            .unwrap_or_else(|e| panic!("{}: {}: {e}", maker.name, first.file));
        assert!(torrent.size > 100 << 20, "{}: {} is {} bytes", maker.name, torrent.name, torrent.size);
        eprintln!(
            "{}: {} listed; {} = {} ({} bytes)",
            maker.name,
            listed.len(),
            first.name,
            torrent.hash,
            torrent.size
        );
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// What an account owns, named by Steam: also what is no longer sold, and with what is
/// not a game told apart. More than one request's worth.
#[test]
#[ignore]
fn live_steam_titles() {
    use crumpet_fetch::steam_titles::{of, Kind};
    let folder = std::env::temp_dir().join(format!("crumpet-live-steam-titles-{}", std::process::id()));
    let owned: Vec<u32> = [72850, 12100, 435870, 431960, 620].into_iter().chain((1300..1700).map(|n| n * 10)).collect();
    let titles = of(net().as_ref(), &folder.join("steam-owned.json"), &owned, &|| true);
    let one = |id: u64| titles.iter().find(|title| title.id == id).unwrap();
    println!("{} of {} named", titles.iter().filter(|title| !title.title.is_empty()).count(), owned.len());
    assert_eq!(titles.len(), owned.len());
    assert!(one(72850).is_a_game() && one(12100).is_a_game(), "no longer sold");
    assert!(one(72850).icon.ends_with(".jpg") && one(72850).cover.contains("library_600x900"));
    assert_eq!((one(435870).kind, one(431960).kind), (Kind::Other, Kind::Program));
    assert!(one(620).players.alone && one(620).players.same_screen && one(620).players.together);
    let _ = std::fs::remove_dir_all(&folder);
}

/// The directory of radio stations answers, most of what is played most can be opened, and a
/// well-known show's feed is read.
#[test]
#[ignore]
fn radio_and_podcasts() {
    use crumpet_fetch::listen::{feed, radio, stream, Ask};
    use std::io::Read;
    let http = net();
    let cache = std::env::temp_dir().join(format!("crumpet-live-listen-{}", std::process::id()));
    let ask = Ask { cache: cache.clone(), ..Ask::default() };
    let page = radio::stations(&*http, &ask, &radio::Wanted::default()).unwrap();
    assert!(page.more && page.stations.len() > 30, "{} stations", page.stations.len());
    let heard = |station: &radio::Station| {
        let mut some = [0; 4000];
        stream::open(&http, &station.address, 0, true).is_ok_and(|mut sound| sound.body.read_exact(&mut some).is_ok())
    };
    let sounding = page.stations.iter().take(12).filter(|station| heard(station)).count();
    assert!(sounding >= 8, "only {sounding} of the 12 most played stations can be heard");
    let show = feed::show(&*http, "https://feeds.npr.org/510289/podcast.xml").unwrap();
    assert!(show.show.title.contains("Planet Money") && show.episodes.len() > 20, "{:?}", show.show);
    let mut some = [0; 4000];
    stream::open(&http, &show.episodes[0].address, 1000, false).unwrap().body.read_exact(&mut some).unwrap();
    let _ = std::fs::remove_dir_all(cache);
}
