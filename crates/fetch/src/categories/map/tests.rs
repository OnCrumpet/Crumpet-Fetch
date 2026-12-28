use super::*;
use crate::categories::{by_key, GAME_KINDS};

/// Every key a table gives is a real category or kind of game.
fn real(filed: Filed) -> bool {
    filed.category.is_none_or(|key| by_key(key).is_some())
        && filed.game.is_none_or(|kind| GAME_KINDS.iter().any(|k| k.key == kind))
}

#[test]
fn freedesktop_categories_say_what_kind_an_app_is_the_narrowest_first() {
    assert_eq!(freedesktop(&["Network", "WebBrowser"]).0, ["browsers"]);
    assert_eq!(freedesktop(&["AudioVideo", "Audio", "Player"]).0, ["music"]);
    assert_eq!(freedesktop(&["AudioVideo", "Video"]).0, ["video"]);
    assert_eq!(freedesktop(&["Graphics", "Photography"]).0, ["photos"]);
    assert_eq!(freedesktop(&["Graphics", "RasterGraphics"]).0, ["graphics"]);
    assert_eq!(freedesktop(&["Utility"]).0, ["utilities"], "only a main category: that one");
    assert_eq!(freedesktop(&["HealthFitness", "Exercise"]).0, ["health"]);
    // A game is a game first, with its kind; a launcher is a game tool, not a game.
    assert_eq!(freedesktop(&["Game", "StrategyGame"]), (vec!["games"], Some("strategy")));
    assert_eq!(freedesktop(&["Game", "LauncherStore"]).1, Some("launchers"));
    // Whatever else it is filed under, and in whatever order.
    assert_eq!(freedesktop(&["Game", "ActionGame", "Simulation", "PackageManager"]).1, Some("launchers"));
    assert_eq!(freedesktop(&["game", "ArcadeGame", "Emulator"]), (vec!["games"], Some("emulators")));
    assert_eq!(freedesktop(&["Game", "PackageManager", "Emulator"]).1, Some("emulators"), "RetroDECK");
    assert_eq!(freedesktop(&["System", "PackageManager"]), (vec!["utilities"], None), "a software centre is no game's");
    assert_eq!(freedesktop(&["GTK", "KDE"]), (vec![], None), "toolkits say nothing");
}

/// Each as Flathub had it on 2026-12-28.
#[test]
fn what_makes_or_shows_things_is_filed_apart_from_what_plays_them() {
    // VLC records, and is a player still; so is MediathekView.
    assert_eq!(freedesktop(&["AudioVideo", "Player", "Recorder"]).0, ["video"]);
    assert_eq!(freedesktop(&["AudioVideo", "Player", "Recorder", "Video"]).0, ["video"]);
    // OBS Studio, Kdenlive and a camera; Audacity, a voice recorder and Bitwig Studio.
    assert_eq!(freedesktop(&["AudioVideo", "Recorder"]).0, ["photos"]);
    assert_eq!(freedesktop(&["AudioVideo", "AudioVideoEditing", "KDE"]).0, ["photos"]);
    assert_eq!(freedesktop(&["AudioVideo", "Photography", "Recorder", "Video"]).0, ["photos"]);
    assert_eq!(freedesktop(&["Audio", "AudioVideo", "AudioVideoEditing"]).0, ["studio"]);
    assert_eq!(freedesktop(&["Audio", "AudioVideo", "Recorder", "Utility"]).0, ["studio"]);
    assert_eq!(freedesktop(&["Audio", "Midi", "Music", "Player", "Recorder", "Sequencer"]).0, ["studio"]);
    // Pictures are looked at in one place and documents in another.
    assert_eq!(freedesktop(&["Graphics", "Viewer"]).0, ["photos"]);
    assert_eq!(freedesktop(&["Graphics", "Office", "Viewer"]).0, ["graphics", "office"]);
    // What is taught is both the subject's and the school's.
    assert_eq!(freedesktop(&["Education", "Math"]).0, ["science", "learning"]);
    assert_eq!(freedesktop(&["Science"]).0, ["science"]);
    assert_eq!(freedesktop(&["Education", "Maps"]).0, ["travel", "learning"]);
    // And what was only a utility has a place of its own.
    assert_eq!(freedesktop(&["Utility", "Security"]).0, ["privacy"]);
    assert_eq!(freedesktop(&["Network", "FileTransfer", "P2P"]).0, ["files"]);
    assert_eq!(freedesktop(&["Office", "Finance"]).0, ["finance"]);
}

#[test]
fn every_stores_list_files_into_bilbys_categories() {
    // Snap's 20, as `/v2/snaps/categories` listed them on 2026-12-03.
    let snap_all = SNAP;
    for name in snap_all {
        assert!(real(snap(name)), "{name}");
        assert_eq!(snap(name).category.is_none(), name == "featured", "{name}: every one but the store's pick");
    }
    // F-Droid's 118.
    let fdroid_all = fdroid_names();
    assert_eq!(fdroid_all.len(), 118);
    let unfiled: Vec<&str> = fdroid_all.iter().copied().filter(|name| fdroid(name).category.is_none()).collect();
    assert!(unfiled.is_empty(), "F-Droid categories filed nowhere: {unfiled:?}");
    assert!(fdroid_all.iter().all(|name| real(fdroid(name))));
    assert!(PLAY.iter().all(|id| real(play(id))));
    assert!(OPENSTORE.iter().all(|name| real(openstore(name))));
    assert_eq!(openstore("Lifestyle"), NOTHING);
    // The 25 of IzzyOnDroid, as its index had them on 2026-12-28.
    for name in [
        "Automation",
        "Connectivity",
        "Development",
        "Food",
        "Games",
        "Graphics",
        "Internet",
        "Messaging",
        "Money",
        "Multimedia",
        "Navigation",
        "Office",
        "Phone & SMS",
        "Reading",
        "Religion",
        "Science & Education",
        "Security",
        "Social Network",
        "Sports & Health",
        "System",
        "Theming",
        "Time",
        "Weather",
        "Writing",
        "Xposed",
    ] {
        assert!(fdroid(name).category.is_some() && real(fdroid(name)), "{name}");
    }
    assert_eq!(fdroid("Strategy Game"), game("strategy"));
    assert_eq!(fdroid("Visual Novel"), game("novel"));
    assert_eq!(fdroid("Emulator"), game("emulators"));
    assert_eq!(fdroid("Workout").category, Some("health"));
    // Google Play, Apple, Microsoft, Steam, GOG.
    assert_eq!(play("VIDEO_PLAYERS").category, Some("video"));
    assert_eq!(play("GAME_ROLE_PLAYING"), game("rpg"));
    assert_eq!(play("GAME_CASUAL"), game("casual"));
    assert_eq!(play("FOOD_AND_DRINK").category, Some("food"));
    assert_eq!(play("BEAUTY"), NOTHING);
    assert_eq!(play("GAME_CASINO"), NOTHING, "gambling is never recommended");
    // Asked the other way: what to ask each store for, to fill a page.
    assert_eq!(names_under(&SNAP, snap, "health", None), ["health-and-fitness"]);
    assert_eq!(names_under(&PLAY, play, "games", Some("racing")), ["GAME_RACING"]);
    assert_eq!(names_under(&PLAY, play, "video", None), ["ENTERTAINMENT", "VIDEO_PLAYERS"]);
    assert!(names_under(&SNAP, snap, "games", Some("racing")).is_empty(), "the Snap Store has no kinds of game");
    assert!(names_under(&fdroid_names(), fdroid, "games", Some("strategy")).contains(&"Strategy Game"));
    assert!(freedesktop_holds(&["Game", "StrategyGame"], "games", Some("strategy")));
    assert!(!freedesktop_holds(&["Game", "StrategyGame"], "games", Some("racing")));
    assert_eq!(apple("Graphics & Design").category, Some("graphics"));
    assert_eq!(apple("Role Playing"), game("rpg"));
    assert_eq!(msstore("Photo + video").category, Some("photos"));
    assert_eq!(msstore("Racing + flying"), game("racing"));
    assert_eq!(msstore("Tools"), game("launchers"));
    assert_eq!(steam("RPG"), game("rpg"));
    assert_eq!(steam("Video Production").category, Some("photos"));
    assert_eq!(steam("Indie"), NOTHING, "not a kind");
    assert_eq!(gog("Role-playing"), game("rpg"));
    assert_eq!(gog("Point-and-click"), game("adventure"));
    assert_eq!(gog("Exploration"), category("games"), "a game, of no kind Crumpet Market has");
    // What people type themselves: only what plainly names a kind.
    assert_eq!(word("video-player").category, Some("video"));
    assert_eq!(word("password-manager").category, Some("privacy"));
    assert_eq!(word("chatgpt").category, Some("ai"));
    assert_eq!(word("rust"), NOTHING);
    assert_eq!(word("ai"), NOTHING, "on everything");
    for filed in [play("TOOLS"), apple("Weather"), msstore("Personalization"), steam("Utilities"), word("ide")] {
        assert!(real(filed));
    }
}
