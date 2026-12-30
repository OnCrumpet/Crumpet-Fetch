use super::*;
use crate::games::joined;
use std::collections::HashMap;
use std::io::{Read, Write};

/// A device made up of files in a folder of this test's own.
struct Device {
    root: PathBuf,
    places: Places,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Device {
    fn new(name: &str, os: Os) -> Device {
        let root = std::env::temp_dir().join(format!("crumpet-elsewhere-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let places = Places {
            os,
            home: root.clone(),
            config: root.join(".config"),
            data: root.join(".local/share"),
            local: root.join("local"),
            shared: root.join("shared"),
            windows: root.join("Windows"),
            applications: vec![root.join("apps")],
            programs: vec![root.join("bin")],
            flatpak: PathBuf::from("flatpak"),
            flatpak_roots: vec![root.join("flatpak")],
            steam_roots: vec![root.join(".local/share/Steam")],
            steamid: None,
            own: Vec::new(),
            registry: Registry::of(""),
            launchers: launchers::bundled(),
        };
        Device { root, places }
    }

    fn put(&self, path: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn folder(&self, path: &str) -> PathBuf {
        let path = self.root.join(path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    /// Text for a file, with this device's folder in it as JSON and the registry write it.
    fn said(&self, text: &str) -> String {
        text.replace("HERE", &self.root.display().to_string().replace('\\', "\\\\"))
    }

    fn found(&self) -> HashMap<String, Copy> {
        let found = look(&self.places);
        assert_eq!(found.unread, [], "nothing else was opened, and all of it was read");
        let many = found.copies.len();
        let by_id: HashMap<_, _> = found.copies.into_iter().map(|copy| (copy.id.to_string(), copy)).collect();
        assert_eq!(by_id.len(), many, "each once");
        by_id
    }

    fn start(&self, copy: &Copy) -> (String, Vec<String>) {
        match start(&self.places, copy.through.as_ref().unwrap()).unwrap() {
            Start::Program { program, args, .. } => (program.file_name().unwrap().to_string_lossy().into_owned(), args),
            Start::Address(address) => (String::new(), vec![address]),
        }
    }
}

fn names(found: &HashMap<String, Copy>) -> Vec<(&str, &str)> {
    let mut all: Vec<_> = found.iter().map(|(id, copy)| (id.as_str(), copy.name.as_str())).collect();
    all.sort_unstable();
    all
}

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|word| word.to_string()).collect()
}

fn gunzip(packed: &[u8]) -> Vec<u8> {
    let mut all = Vec::new();
    flate2::read::GzDecoder::new(packed).read_to_end(&mut all).unwrap();
    all
}

fn heroic(device: &Device, home: &str) {
    device.put(
        "games/glass/goggame-1207658924.info",
        r#"{"gameId":"1207658924","rootGameId":"1207658924","name":"Glasswing"}"#,
    );
    device.put(
        "games/glass/goggame-1207658000.info",
        r#"{"gameId":"1207658000","rootGameId":"1207658924","name":"Glasswing: Hats"}"#,
    );
    device.put("games/lantern/gameinfo", "Lantern Row\n1.2\n");
    device.folder("games/orchard");
    device.folder("games/reef");
    let cover = device.put("games/cover.png", "x");
    device.put("games/own/quiet.exe", "x");
    let put = |path: &str, text: &str| drop(device.put(&format!("{home}/{path}"), device.said(text)));
    put(
        "gog_store/installed.json",
        r#"{"installed":[
            {"appName":"1207658924","install_path":"HERE/games/glass","is_dlc":false},
            {"appName":"1207658000","install_path":"HERE/games/glass","is_dlc":true},
            {"appName":"1207659999","install_path":"HERE/games/gone","is_dlc":false},
            {"install_path":7}, null,
            {"appName":"--evil &","install_path":"HERE/games/glass"},
            {"appName":"1207650001","install_path":"HERE/games/lantern"}]}"#,
    );
    put(
        "legendaryConfig/legendary/installed.json",
        r#"{"Sugar":{"title":"Orchard","install_path":"HERE/games/orchard","is_dlc":false},
            "../user":{"title":"Orchard","install_path":"HERE/games/orchard"}}"#,
    );
    put("legendaryConfig/legendary/metadata/Sugar.json", r#"{"app_name":"Sugar","metadata":{"namespace":"0A1b"}}"#);
    put("nile_config/nile/installed.json", r#"[{"id":"amzn1.adg.product.0c12-ab","path":"HERE/games/reef"}]"#);
    put("nile_config/nile/library.json", r#"[{"product":{"id":"amzn1.adg.product.0c12-ab","title":"Reef"}}]"#);
    let own = r#"{"games":[
        {"app_name":"qB1","title":"Quiet Bay","is_installed":true,"art_square":"file://COVER",
         "install":{"executable":"HERE/games/own/quiet.exe"}},
        {"app_name":"web1","title":"Moss Garden","browserUrl":"https://example.org","install":{}},
        {"app_name":"gone1","title":"Tidewater","install":{"executable":"HERE/games/own/gone.exe"}}]}"#;
    put("sideload_apps/library.json", &own.replace("COVER", &cover.display().to_string().replace('\\', "\\\\")));
    put(
        "store/timestamp.json",
        r#"{"1207658924":{"firstPlayed":"2026-11-01T10:00:00.000Z","lastPlayed":"2026-12-01T10:00:30.000Z","totalPlayed":90},
            "amzn1":{"adg":{"product":{"0c12-ab":{"totalPlayed":2}}}},
            "Sugar":{"totalPlayed":-5,"lastPlayed":"soon"}}"#,
    );
    // Who is signed in. Each would be noted as unread, were it opened.
    for secret in ["gog_store/auth.json", "gog_store/config.json", "store/config.json", "nile_config/nile/user.json"] {
        put(secret, "not to be opened");
    }
    put("legendaryConfig/legendary/user.json", "not to be opened");
    put("store_cache/gog_library.json", "not to be opened");
}

#[test]
fn heroics_games_of_every_store_are_found_and_started_by_it() {
    let device = Device::new("heroic", Os::Linux);
    heroic(&device, ".config/heroic");
    device.put("bin/heroic", "x");
    let found = device.found();
    let all = [
        ("amazon:0c12-ab", "Reef"),
        ("elsewhere:heroic/qB1", "Quiet Bay"),
        ("elsewhere:heroic/web1", "Moss Garden"),
        ("epic:0a1b", "Orchard"),
        ("gog:1207650001", "Lantern Row"),
        ("gog:1207658924", "Glasswing"),
    ];
    assert_eq!(names(&found), all);
    let glass = &found["gog:1207658924"];
    assert!(glass.installed);
    assert_eq!((glass.played, glass.last), (90 * 60, 1_796_119_230));
    assert_eq!(found["amazon:0c12-ab"].played, 120, "its id has dots in it");
    assert_eq!((found["epic:0a1b"].played, found["epic:0a1b"].last), (0, 0));
    assert!(found["elsewhere:heroic/qB1"].cover.ends_with("cover.png"));
    let own_name = |id: &str| found[id].through.as_ref().unwrap().own_name;
    assert!(own_name("elsewhere:heroic/qB1") && !own_name("epic:0a1b"));
    assert_eq!(device.start(glass), ("heroic".into(), words(&["heroic://launch/gog/1207658924"])));
    assert_eq!(device.start(&found["epic:0a1b"]).1, ["heroic://launch/legendary/Sugar"]);
    assert_eq!(device.start(&found["amazon:0c12-ab"]).1, ["heroic://launch/nile/amzn1.adg.product.0c12-ab"]);
    assert_eq!(device.start(&found["elsewhere:heroic/qB1"]).1, ["heroic://launch/sideload/qB1"]);

    // The game GOG's account owns is this one.
    let mut owned = Copy::new(SourceKind::Gog, "1207658924", "Glasswing: Definitive Edition");
    owned.cover = "tall.jpg".into();
    let games = joined([owned, glass.clone()]);
    assert_eq!((games.len(), games[0].copies.len()), (1, 1));
    let one = games[0].first();
    assert!(one.installed && one.cover == "tall.jpg" && one.through.as_ref().unwrap().launcher == Launcher::Heroic);
}

#[test]
fn heroic_from_flathub_is_started_as_a_flatpak() {
    let device = Device::new("heroic-flatpak", Os::Linux);
    heroic(&device, ".var/app/com.heroicgameslauncher.hgl/config/heroic");
    device.folder("flatpak/app/com.heroicgameslauncher.hgl");
    // Its own program is here as well, and knows nothing of these.
    device.put("bin/heroic", "x");
    let found = device.found();
    let quiet = &found["elsewhere:heroic/flatpak:qB1"];
    let asked = ["run", "com.heroicgameslauncher.hgl", "heroic://launch/sideload/qB1"];
    assert_eq!(device.start(quiet), ("flatpak".into(), words(&asked)));
}

#[test]
fn a_launcher_that_is_gone_shows_nothing() {
    let device = Device::new("gone", Os::Linux);
    heroic(&device, ".config/heroic");
    device.put(
        ".local/share/lutris/pga.db",
        gunzip(include_bytes!("../../tests/fixtures/elsewhere/lutris-hidden.db.gz")),
    );
    assert_eq!(names(&device.found()), []);
    // An AppImage that put an entry in the menu is there: by what opens its links.
    device
        .put("apps/heroic.desktop", "[Desktop Entry]\nExec=/x/Heroic.AppImage %u\nMimeType=x-scheme-handler/heroic;\n");
    let found = device.found();
    assert_eq!(found.len(), 6);
    assert_eq!(device.start(&found["epic:0a1b"]), (String::new(), words(&["heroic://launch/legendary/Sugar"])));

    // Taken away since: it says so, and where to get it.
    std::fs::remove_file(device.root.join("apps/heroic.desktop")).unwrap();
    let through = found["epic:0a1b"].through.as_ref().unwrap();
    let told = why_not(&device.places, through).unwrap();
    assert_eq!(told.summary, "Heroic was not found on this device.");
    let Action::InstallFirst(first) = &told.action else { panic!("{told:?}") };
    assert_eq!((first.name.as_str(), first.any.len()), ("Heroic", 1));
    assert_eq!(first.any[0].to_string(), "flathub:com.heroicgameslauncher.hgl");
    std::fs::remove_dir_all(device.root.join("games/orchard")).unwrap();
    let told = why_not(&device.places, through).unwrap().about("Orchard");
    assert_eq!(told.summary, "Orchard is not where it was installed any more.");
    assert_eq!(through.kept_by(), "Updated and removed in Heroic.");
}

// (Paths of Linux, where alone this program is.)
#[cfg(unix)]
#[test]
fn what_lutris_has_is_found_by_the_store_it_is_from() {
    let device = Device::new("lutris", Os::Linux);
    device.put("bin/lutris", "x");
    let db = gunzip(include_bytes!("../../tests/fixtures/elsewhere/lutris-pga.db.gz"));
    device.put(".local/share/lutris/pga.db", &db);
    device.put(".cache/lutris/coverart/orchard.jpg", "x");
    device.put(".local/share/icons/hicolor/128x128/apps/lutris_orchard.png", "x");
    device.put(".local/share/Steam/steamapps/appmanifest_620.acf", "\"AppState\"\n{\n\t\"StateFlags\"\t\t\"4\"\n}\n");
    // (Two of the games in the list are said to be in folders that are not there.)
    let found = device.found();
    let all = [
        ("amazon:0c12-ab", "Reef"),
        ("elsewhere:lutris/6", "Moss Garden"),
        ("elsewhere:lutris/9", "Harbour"),
        ("epic:0a1b2c", "Orchard"),
        ("steam:620", "Lantern Row"),
    ];
    assert_eq!(names(&found), all, "neither the launcher nor what is not installed");
    let orchard = &found["epic:0a1b2c"];
    assert!(orchard.cover.ends_with("orchard.jpg") && orchard.icon.ends_with("lutris_orchard.png"));
    assert_eq!(device.start(orchard), ("lutris".into(), words(&["lutris:rungameid/3"])));

    // A console's game is not the one a store sells under its name.
    let moss = found["elsewhere:lutris/6"].clone();
    assert!(moss.through.as_ref().unwrap().own_name);
    assert_eq!(joined([moss, Copy::new(SourceKind::Steam, "77", "Moss Garden")]).len(), 2);

    // One that Lutris's own installer set up is called what that says.
    let harbour = found["elsewhere:lutris/9"].clone();
    assert_eq!(joined([harbour, Copy::new(SourceKind::Steam, "78", "Harbour")]).len(), 1);

    // The one from Flathub counts its games by itself.
    device.put(".var/app/net.lutris.Lutris/data/lutris/pga.db", &db);
    device.folder("flatpak/app/net.lutris.Lutris");
    let ids: Vec<String> = look(&device.places).copies.iter().map(|copy| copy.id.key.clone()).collect();
    assert!(ids.contains(&"lutris/6".to_string()) && ids.contains(&"lutris/flatpak:6".to_string()));
}

/// Lutris keeps a game as installed when Flatpak or Steam has taken it off. (The list is
/// Lutris's own form of one, with games put into it here.)
#[test]
fn a_game_flatpak_or_steam_took_off_is_not_shown_as_installed_by_lutris() {
    let mut device = Device::new("lutris-gone", Os::Linux);
    device.put("bin/lutris", "x");
    let db = gunzip(include_bytes!("../../tests/fixtures/elsewhere/lutris-from-stores.db.gz"));
    device.put(".local/share/lutris/pga.db", &db);
    // Lutris put this one in a folder itself, and Steam knows nothing of it.
    let reef = ("steam:630", "Reef");
    assert_eq!(names(&device.found()), [reef]);
    device.folder("flatpak/app/org.example.Glasswing");
    let manifest = |flags: u32| format!("\"AppState\"\n{{\n\t\"StateFlags\"\t\t\"{flags}\"\n}}\n");
    // On another drive, as Steam's list of its folders says.
    let folders = "\"libraryfolders\"\n{\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"HERE/drive\"\n\t}\n}\n";
    device.put(".local/share/Steam/steamapps/libraryfolders.vdf", device.said(folders));
    let row = "drive/steamapps/appmanifest_620.acf";
    device.put(row, manifest(4));
    assert_eq!(
        names(&device.found()),
        [("flathub:org.example.Glasswing", "Glasswing"), ("steam:620", "Lantern Row"), reef]
    );
    device.put(row, manifest(1026));
    assert!(!device.found().contains_key("steam:620"), "still coming");
    // Where no Steam's folder is known, nothing says that it is gone.
    device.places.steam_roots.clear();
    assert!(device.found().contains_key("steam:620"));
}

/// The list is one Lutris 0.5.14 wrote, with a game hidden in it.
#[test]
fn a_game_hidden_in_lutris_stays_hidden() {
    let device = Device::new("lutris-hidden", Os::Linux);
    device.put("bin/lutris", "x");
    let db = gunzip(include_bytes!("../../tests/fixtures/elsewhere/lutris-hidden.db.gz"));
    device.put(".local/share/lutris/pga.db", db);
    let found = device.found();
    assert_eq!(names(&found), [("elsewhere:lutris/1", "Tidewater")]);
    assert_eq!(found["elsewhere:lutris/1"].played, 5408);
    assert_eq!(found["elsewhere:lutris/1"].last, 1_798_570_353);
    // It was added by hand, and its name typed: no store's game is known by that.
    let typed = found["elsewhere:lutris/1"].clone();
    assert_eq!(joined([typed, Copy::new(SourceKind::Steam, "77", "Tidewater")]).len(), 2);
}

/// Written by Bottles' own code (`BottleConfig.dump`), but for the folder. A long path goes
/// on over the next line.
#[cfg(unix)]
const BOTTLE: &str = r#"Arch: win64
Environment: Gaming
Environment_Variables: {}
External_Programs:
    1f0c:
        executable: glasswing.exe
        folder: /x
        id: 1f0c
        name: "Glasswing: \xC9t\xE9 \u5EAD"
        path: HERE/a long folder name with many words in it so that it is over/eighty
            letters long for certain/glasswing.exe
    2a:
        arguments: ''
        executable: tide.exe
        id: 2a
        name: Tidewater
        path: C:\Games\Tide\tide.exe
        removed: true
    3b:
        executable: reef.exe
        id: 3b
        name: Reef
        path: C:\Games\Reef\reef.exe
Inherited_Environment_Variables: []
Name: 'Ada''s games: old'
Notes: ''
Path: Adas-games-old
"#;

// (Paths of Linux, where alone this program is.)
#[cfg(unix)]
#[test]
fn programs_in_bottles_made_for_games_are_found() {
    let device = Device::new("bottles", Os::Linux);
    device.folder("flatpak/app/com.usebottles.bottles");
    let home = ".var/app/com.usebottles.bottles/data/bottles";
    let glass =
        "a long folder name with many words in it so that it is over/eighty letters long for certain/glasswing.exe";
    device.put(glass, "x");
    device.put(
        &format!("{home}/bottles/Adas-games-old/bottle.yml"),
        BOTTLE.replace("HERE", &device.root.display().to_string()),
    );
    device.put(&format!("{home}/bottles/Adas-games-old/drive_c/Games/Reef/reef.exe"), "x");
    device.put(&format!("{home}/bottles/Adas-games-old/drive_c/Games/Tide/tide.exe"), "x");
    device.put(&format!("{home}/bottles/Adas-games-old/grids/9c.png"), "x");
    // In a bottle for something else, only what is in Bottles' own library.
    let office = "Environment: Application\nExternal_Programs:\n    4c:\n        id: 4c\n        name: Orchard\n        \
                  path: C:\\o.exe\n    5d:\n        id: 5d\n        name: Letters\n        path: C:\\o.exe\nName: Work\n";
    // Its name would be an option to Bottles.
    let dash = "Environment: Gaming\nExternal_Programs:\n    6d:\n        id: 6d\n        name: --lantern\n        \
                path: C:\\o.exe\nName: Dash\n";
    device.put(&format!("{home}/bottles/Dash/bottle.yml"), dash);
    device.put(&format!("{home}/bottles/Dash/drive_c/o.exe"), "x");
    device
        .put(&format!("{home}/bottles/Dashed/bottle.yml"), dash.replace("--lantern", "Lantern").replace("Dash", "-b"));
    device.put(&format!("{home}/bottles/Dashed/drive_c/o.exe"), "x");
    device.put(&format!("{home}/bottles/Work/bottle.yml"), office);
    device.put(&format!("{home}/bottles/Work/drive_c/o.exe"), "x");
    device.put(
        &format!("{home}/library.yml"),
        "u1:\n  bottle:\n    name: Work\n    path: Work\n  id: 4c\n  name: Orchard\n  thumbnail: null\nu2:\n  bottle:\n    \
         name: 'Ada''s games: old'\n    path: Adas-games-old\n  id: 3b\n  name: Reef\n  thumbnail: grid:9c.png\n",
    );
    let found = device.found();
    let all = [
        ("elsewhere:bottles/flatpak:Adas-games-old/1f0c", "Glasswing: \u{c9}t\u{e9} \u{5ead}"),
        ("elsewhere:bottles/flatpak:Adas-games-old/3b", "Reef"),
        ("elsewhere:bottles/flatpak:Work/4c", "Orchard"),
    ];
    assert_eq!(names(&found), all);
    let reef = &found["elsewhere:bottles/flatpak:Adas-games-old/3b"];
    assert!(reef.through.as_ref().unwrap().own_name);
    assert!(reef.cover.ends_with("9c.png"));
    let asked =
        ["run", "--command=bottles-cli", "com.usebottles.bottles", "run", "-b", "Ada's games: old", "-p", "Reef"];
    assert_eq!(device.start(reef), ("flatpak".into(), words(&asked)));
}

/// Steam's file of shortcuts, as Steam writes it.
fn shortcuts_file(all: &[(u32, &str, &str, &str, u32)]) -> Vec<u8> {
    let mut file = b"\0shortcuts\0".to_vec();
    for (at, (id, name, exe, options, hidden)) in all.iter().enumerate() {
        file.extend(format!("\0{at}\0").bytes());
        let number = |key: &str, value: u32, file: &mut Vec<u8>| {
            file.extend(format!("\x02{key}\0").bytes());
            file.extend(value.to_le_bytes());
        };
        if *id != 0 {
            number("appid", *id, &mut file);
        }
        for (key, value) in [("AppName", name), ("Exe", exe), ("StartDir", &"./"), ("LaunchOptions", options)] {
            file.extend(format!("\x01{key}\0{value}\0").bytes());
        }
        number("IsHidden", *hidden, &mut file);
        number("LastPlayTime", 1_735_000_000, &mut file);
        file.extend(b"\0tags\0\x010\0favorite\0\x08\x08");
    }
    file.extend(b"\x08\x08");
    file
}

#[test]
fn games_added_to_steam_by_hand_are_found_once() {
    let mut device = Device::new("steam", Os::Linux);
    device.put("bin/steam", "x");
    let game = device.put("my games/tide water", "x");
    let own = device.put("crumpet/orchard", "x");
    device.places.own = vec![own.clone()];
    let config = ".local/share/Steam/userdata/22/config";
    let gone = device.root.join("nowhere").display().to_string();
    let (game, own) = (format!("\"{}\"", game.display()), format!("\"{}\"", own.display()));
    let file = shortcuts_file(&[
        (3_000_000_001, "Tidewater", &game, "", 0),
        (3_000_000_002, "Hidden", &game, "", 1),
        (3_000_000_003, "Glasswing", "\"flatpak\"", "run com.heroicgameslauncher.hgl \"heroic://launch/gog/1\"", 0),
        (3_000_000_004, "Orchard", &own, "", 0),
        (3_000_000_005, "Gone", &gone, "", 0),
        (0, "Reef", "reef", "", 0),
    ]);
    device.put(&format!("{config}/shortcuts.vdf"), &file);
    device.put(&format!("{config}/grid/3000000001p.jpg"), "x");
    let found = device.found();
    // Reef is from before Steam wrote its number down: zlib's crc32 of "reefReef", and the top bit.
    let all = [("elsewhere:steam/2412880815", "Reef"), ("elsewhere:steam/3000000001", "Tidewater")];
    assert_eq!(names(&found), all);
    let tide = &found["elsewhere:steam/3000000001"];
    assert_eq!((tide.last, tide.cover.ends_with("3000000001p.jpg")), (1_735_000_000, true));
    assert_eq!(device.start(tide).1, [format!("steam://rungameid/{}", (3_000_000_001u64 << 32) + 0x0200_0000)]);

    assert!(tide.through.as_ref().unwrap().own_name, "the person wrote its name");

    // Of two accounts, the one Crumpet is signed in to.
    device
        .put(".local/share/Steam/userdata/33/config/shortcuts.vdf", shortcuts_file(&[(9, "Moss Garden", "m", "", 0)]));
    for (account, name) in [(22u64, "Tidewater"), (33, "Moss Garden")] {
        device.places.steamid = Some((76_561_197_960_265_728 + account).to_string());
        assert!(device.found().values().any(|copy| copy.name == name), "{name}");
    }

    // One cut off anywhere is no list, and never a crash.
    device.places.steamid = Some((76_561_197_960_265_728u64 + 22).to_string());
    for end in 1..file.len() - 1 {
        device.put(&format!("{config}/shortcuts.vdf"), &file[..end]);
        let found = look(&device.places);
        assert_eq!((found.copies.len(), found.unread.len()), (0, 1), "cut off at {end}");
    }
}

/// Steam's address goes to its own program where there is one, which knows nothing of what
/// was added to the Steam from Flathub.
#[test]
fn with_both_steams_here_a_shortcut_is_asked_of_the_one_that_has_it() {
    let mut device = Device::new("two-steams", Os::Linux);
    let sandbox = ".var/app/com.valvesoftware.Steam/.local/share/Steam";
    device.places.steam_roots.push(device.root.join(sandbox));
    device.folder("flatpak/app/com.valvesoftware.Steam");
    device.put(&format!("{sandbox}/userdata/22/config/shortcuts.vdf"), shortcuts_file(&[(7, "Reef", "reef", "", 0)]));
    let address = format!("steam://rungameid/{}", (7u64 << 32) + 0x0200_0000);
    let how = |device: &Device| device.start(&device.found()["elsewhere:steam/7"]);
    // The Flatpak alone: whoever opens the address asks that.
    assert_eq!(how(&device), (String::new(), vec![address.clone()]));
    let program = device.put("bin/steam", "x");
    assert_eq!(how(&device), ("flatpak".into(), words(&["run", "com.valvesoftware.Steam", &address])));

    // The other way round: only the Flatpak is left to take the address, which has not this one.
    std::fs::remove_dir_all(device.root.join(".var")).unwrap();
    let native = ".local/share/Steam/userdata/22/config/shortcuts.vdf";
    device.put(native, shortcuts_file(&[(7, "Reef", "reef", "", 0)]));
    assert_eq!(how(&device), (String::new(), vec![address]));
    std::fs::remove_file(program).unwrap();
    device.put("apps/steam.desktop", "MimeType=x-scheme-handler/steam;\n");
    assert_eq!(names(&device.found()), []);
    std::fs::remove_dir_all(device.root.join("flatpak")).unwrap();
    assert_eq!(device.found().len(), 1, "opened by what the menu names");
}

fn receipt(text: &str) -> Vec<u8> {
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(text.as_bytes()).unwrap();
    packed.finish().unwrap()
}

#[test]
fn itchs_games_are_found_by_their_receipts_and_its_database_is_left_alone() {
    let device = Device::new("itch", Os::Linux);
    device.put("apps/io.itch.itch.desktop", "MimeType=x-scheme-handler/itchio;x-scheme-handler/itch;\n");
    let game = r#"{"game":{"id":3,"title":"Reef\nof old","classification":"game"},"files":["reef"]}"#;
    device.put(".config/itch/apps/reef/.itch/receipt.json.gz", receipt(game));
    // With the address of its page it is the source's own game, found or bought there.
    let tide = r#"{"game":{"id":5,"url":"https://glasswing.itch.io/tidewater","title":"Tidewater"}}"#;
    device.put(".config/itch/apps/tide/.itch/receipt.json.gz", receipt(tide));
    let odd = r#"{"game":{"id":6,"url":"https://example.org/a/b","title":"Moss"}}"#;
    device.put(".config/itch/apps/odd/.itch/receipt.json.gz", receipt(odd));
    let book = r#"{"game":{"id":4,"title":"A book","classification":"book"}}"#;
    device.put(".config/itch/apps/book/.itch/receipt.json.gz", receipt(book));
    device.put(".config/itch/db/butler.db", "not to be opened");
    let found = device.found();
    let expected =
        [("elsewhere:itch/3", "Reef of old"), ("elsewhere:itch/6", "Moss"), ("itch:glasswing/tidewater", "Tidewater")];
    assert_eq!(names(&found), expected);
    let mut owned = Copy::new(SourceKind::Itch, "glasswing/tidewater", "Tidewater");
    owned.icon = "cover".into();
    let steams = [("1", "Tidewater"), ("2", "Moss")].map(|(id, name)| Copy::new(SourceKind::Steam, id, name));
    let all = found.values().cloned().chain([owned]).chain(steams);
    let games = crate::games::joined(all);
    assert_eq!(games.len(), 5, "its owned copy is the same one, and no store's game is it by its name");
    let tide = games.iter().find(|game| game.first().id.source == SourceKind::Itch).unwrap();
    assert!(tide.installed() && tide.first().icon == "cover");
    assert!(tide.first().through.as_ref().unwrap().only_page, "itch's app has it");
    assert_eq!(device.start(&found["elsewhere:itch/3"]).1, ["itch://games/3"]);
    assert!(found["elsewhere:itch/3"].through.as_ref().unwrap().only_page, "a client does not say Play");
}

/// A field of a message of Protocol Buffers.
fn field(number: u8, bytes: &[u8]) -> Vec<u8> {
    let mut all = vec![number << 3 | 2];
    let mut long = bytes.len();
    while long > 0x7f {
        all.push(long as u8 & 0x7f | 0x80);
        long >>= 7;
    }
    all.push(long as u8);
    all.extend(bytes);
    all
}

fn battle_net_list(games: &[(&str, &Path)]) -> Vec<u8> {
    let one = |(uid, folder): &(&str, &Path)| {
        let settings = field(1, folder.display().to_string().as_bytes());
        field(1, &[field(1, uid.as_bytes()), field(2, b"x"), field(3, &settings), vec![0x20, 0x96, 0x01]].concat())
    };
    games.iter().flat_map(one).collect()
}

const REGISTRY: &str = r#"Windows Registry Editor Version 5.00

[HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\GOG.com\GalaxyClient\paths]
"client"="HERE/galaxy"
[HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\GOG.com\Games\1207658924]
"gameName"="Glasswing"
"path"="HERE/games/glass"
"dependsOn"=""
[HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\GOG.com\Games\1207658000]
"gameName"="Glasswing: Hats"
"path"="HERE/games/glass"
"dependsOn"="1207658924"
[HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Battle.net]
"UninstallString"="\"C:\\Agent\\Blizzard Uninstaller.exe\" --lang=enUS -uid=battle.net --displayname=\"Battle.net\""
"InstallLocation"="HERE/bnet"
[HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\{0A}]
"DisplayName"="Tidewater"
"InstallLocation"="HERE/games/tide"
"UninstallString"="\"C:\\Program Files\\Common Files\\EAInstaller\\Tidewater\\Cleanup.exe\" uninstall_game -autologging"
[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 1222670]
"DisplayName"="Salt Road"
"InstallLocation"="HERE/steamapps/common/Salt Road"
"UninstallString"="\"C:\\Program Files (x86)\\Steam\\steam.exe\" steam://uninstall/1222670"
[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 1222671]
"DisplayName"="Salt Road"
"InstallLocation"="HERE/steamapps/common/Salt Road"
"UninstallString"="\"C:\\Program Files\\Common Files\\EAInstaller\\Salt Road\\Cleanup.exe\" uninstall_game"
[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{0B}]
"DisplayName"="Salt Road"
"InstallLocation"="HERE/steamapps/common/Salt Road"
"UninstallString"="\"C:\\Another\\remove.exe\""
[HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Uplay Install 5266]
"DisplayName"="Orchard"
[HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs\5266]
"InstallDir"="HERE/games/orchard"
[HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs\99001]
"InstallDir"="HERE/games/lantern"
[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Rockstar Games Launcher]
"DisplayName"="Rockstar Games Launcher"
"InstallLocation"="HERE/rockstar"
"UninstallString"="C:\\Program Files\\Rockstar Games\\Launcher\\uninstall.exe"
[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{5E}]
"DisplayName"="Quiet Bay"
"InstallLocation"="HERE/games/quiet"
"UninstallString"="\"C:\\Program Files\\Rockstar Games\\Launcher\\Launcher.exe\" -enableFullMode -uninstall=quietbay"
[HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\Riot Game lantern.live]
"DisplayName"="Lantern Keeper"
"InstallLocation"="HERE/games/lantern"
"UninstallString"="\"HERE/riot/RiotClientServices.exe\" --uninstall-product=lantern --uninstall-patchline=live"
[HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\Riot Game riot_client.]
"DisplayName"="Riot Client"
"InstallLocation"="HERE/riot"
"UninstallString"="\"HERE/riot/RiotClientServices.exe\" --uninstall-product=riot_client --uninstall-patchline=KeystoneFoundationLiveWin"
[HKEY_CURRENT_USER\Software\Legacy Games\Moss Garden]
"InstallerUUID"="1f0c-77"
"ProductName"="Moss Garden"
"InstDir"="HERE/games/moss"
"GameExe"="moss.exe"
[HKEY_CURRENT_USER\Software\Legacy Games\Out]
"InstallerUUID"="1f0c-78"
"ProductName"="Leads out"
"InstDir"="HERE/games/moss"
"GameExe"="..\\..\\bnet\\Battle.net.exe"
[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\GamingServices\PackageRepository\Root\0a\1]
"Package"="Maker.Ember_1.0.2.0_x64__8wekyb3d8bbwe"
"Root"="HERE/games/ember"
[HKEY_CLASSES_ROOT\com.epicgames.launcher]
[HKEY_CLASSES_ROOT\origin2]
[HKEY_CLASSES_ROOT\uplay]
[HKEY_CLASSES_ROOT\amazon-games]
"#;

#[test]
fn each_launcher_on_windows_is_read_and_asked_in_its_own_way() {
    let mut device = Device::new("windows", Os::Windows);
    device.places.registry = Registry::of(&device.said(REGISTRY));
    for program in [
        "galaxy/GalaxyClient.exe",
        "bnet/Battle.net.exe",
        "rockstar/Launcher.exe",
        "riot/RiotClientServices.exe",
        "games/moss/moss.exe",
        "Windows/explorer.exe",
    ] {
        device.put(program, "x");
    }
    for folder in ["glass", "orchard", "lantern", "quiet", "hearth", "row"] {
        device.folder(&format!("games/{folder}"));
    }
    let item = |file: &str, app: &str, more: &str| {
        let text = format!(
            r#"{{"AppName":"{app}","CatalogNamespace":"0A1b","CatalogItemId":"77aa","DisplayName":"Lantern Row",
                "InstallLocation":"HERE/games/row"{more}}}"#
        );
        device.put(&format!("shared/Epic/EpicGamesLauncher/Data/Manifests/{file}.item"), device.said(&text));
    };
    item("1", "Sugar", r#","AppCategories":["public","games"]"#);
    item("2", "SugarHats", r#","AppCategories":["addons"]"#);
    item("3", "Sugar&calc", "");
    // (The second is one bought at Steam, which has EA's note as well and is not the EA app's.)
    for (folder, number) in [("games/tide", "1026023"), ("steamapps/common/Salt Road", "1026024")] {
        device.put(
            &format!("{folder}/__Installer/installerdata.xml"),
            format!("<DiPManifest><contentIDs><contentID>{number}</contentID></contentIDs></DiPManifest>"),
        );
    }
    device.put(
        "games/ember/MicrosoftGame.config",
        r#"<Game configVersion="1"><Identity Name="Maker.Ember"/><ExecutableList><Executable Name="e.exe" Id="Ember"/>
           </ExecutableList><ShellVisuals DefaultDisplayName="Ember &amp; Ash" /><StoreId>9NBLGGH4R315</StoreId></Game>"#,
    );
    let (hearth, agent) = (device.root.join("games/hearth"), device.root.join("bnet"));
    device.put("shared/Battle.net/Agent/product.db", battle_net_list(&[("agent", &agent), ("hs_beta", &hearth)]));
    // (A real SQLite file, made up by the columns Playnite asks for. The folder in it is two
    // hundred letters, so that this device's can be put in its place, made as long.)
    let mut list = gunzip(include_bytes!("../../tests/fixtures/elsewhere/amazon-installed.sqlite.gz"));
    let reef = format!("{:/<200}", device.folder("games/reef").display().to_string());
    while let Some(at) = list.windows(200).position(|part| part == [b'F'; 200]) {
        list[at..at + 200].copy_from_slice(reef.as_bytes());
    }
    device.put("local/Amazon Games/Data/Games/Sql/GameInstallInfo.sqlite", list);

    let found = device.found();
    let all = [
        ("amazon:0c12-ab", "Reef"),
        ("elsewhere:ea/1026023", "Tidewater"),
        ("elsewhere:legacy-games/1f0c-77", "Moss Garden"),
        ("elsewhere:riot/lantern.live", "Lantern Keeper"),
        ("elsewhere:rockstar/quietbay", "Quiet Bay"),
        ("elsewhere:ubisoft/99001", "lantern"),
        ("epic:0a1b", "Lantern Row"),
        ("gog:1207658924", "Glasswing"),
        ("launcher:battle-net/hearthstone", "Hearthstone"),
        ("launcher:ubisoft-connect/far-cry-6", "Orchard"),
        ("msstore:9NBLGGH4R315", "Ember & Ash"),
    ];
    assert_eq!(names(&found), all);
    let path = |end: &str| format!("{}/games/{end}", device.root.display());
    let asked = |id: &str| device.start(&found[id]);
    let glass = format!("/path={}", path("glass"));
    assert_eq!(
        asked("gog:1207658924"),
        ("GalaxyClient.exe".into(), words(&["/command=runGame", "/gameId=1207658924", &glass]))
    );
    assert_eq!(
        asked("launcher:battle-net/hearthstone"),
        ("Battle.net.exe".into(), words(&["--exec=launch WTCG"])),
        "one word, with a space in it"
    );
    assert_eq!(asked("amazon:0c12-ab").1, ["amazon-games://play/amzn1.adg.product.0c12-ab"]);
    assert_eq!(asked("elsewhere:ea/1026023").1, ["origin2://game/launch?offerIds=1026023"]);
    assert_eq!(asked("launcher:ubisoft-connect/far-cry-6").1, ["uplay://launch/5266"]);
    assert_eq!(
        asked("elsewhere:rockstar/quietbay"),
        ("Launcher.exe".into(), words(&["-launchTitleInFolder", &path("quiet")]))
    );
    assert_eq!(
        asked("elsewhere:riot/lantern.live"),
        ("RiotClientServices.exe".into(), words(&["--launch-product=lantern", "--launch-patchline=live"]))
    );
    assert_eq!(
        asked("msstore:9NBLGGH4R315"),
        ("explorer.exe".into(), words(&["shell:AppsFolder\\Maker.Ember_8wekyb3d8bbwe!Ember"]))
    );
    let epic = "com.epicgames.launcher://apps/0A1b%3A77aa%3ASugar?action=launch&silent=true";
    assert_eq!(asked("epic:0a1b").1, [epic]);
    let moss = start(&device.places, found["elsewhere:legacy-games/1f0c-77"].through.as_ref().unwrap()).unwrap();
    assert!(
        matches!(moss, Start::Program { args, folder: Some(folder), .. } if args.is_empty() && folder.ends_with("moss"))
    );

    // The launchers gone, with the notes they left: only what needs none.
    device.places.registry = Registry::of(&device.said(REGISTRY.split("[HKEY_CLASSES_ROOT").next().unwrap()));
    for program in ["galaxy", "bnet", "rockstar", "riot"] {
        std::fs::remove_dir_all(device.root.join(program)).unwrap();
    }
    let left: Vec<String> = device.found().into_values().map(|copy| copy.name).collect();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.contains(&"Moss Garden".to_string()) && left.contains(&"Ember & Ash".to_string()));
}

#[test]
fn on_a_mac_the_launchers_apps_are_asked() {
    let device = Device::new("mac", Os::MacOs);
    let home = device.root.join(".config");
    let mut places = device.places.clone();
    places.data = home;
    places.steam_roots.clear();
    let device = Device { root: device.root.clone(), places };
    device.folder("apps/GOG Galaxy.app");
    device.folder("apps/Epic Games Launcher.app");
    device.folder("apps/Battle.net.app");
    device.folder("apps/Heroic.app");
    heroic(&device, ".config/heroic");
    device.put(
        "apps/Quiet Bay.app/Contents/Resources/goggame-1207650077.info",
        r#"{"gameId":"1207650077","name":"Quiet Bay"}"#,
    );
    let row = device.folder("games/row");
    let text = r#"{"AppName":"Row","CatalogNamespace":"0c0c","CatalogItemId":"77aa","DisplayName":"Lantern Keeper",
                   "InstallLocation":"HERE/games/row"}"#;
    device.put(".config/Epic/EpicGamesLauncher/Data/Manifests/1.item", device.said(text));
    device.put("shared/Battle.net/Agent/product.db", battle_net_list(&[("wow", &row)]));
    let found = device.found();
    assert_eq!(found.len(), 9, "{:?}", names(&found));
    assert_eq!(device.start(&found["gog:1207650077"]).1, ["goggalaxy://openGameView/1207650077"]);
    let only_page = |id: &str| found[id].through.as_ref().unwrap().only_page;
    assert!(only_page("gog:1207650077") && !only_page("gog:1207658924"));
    assert_eq!(device.start(&found["gog:1207658924"]).1, ["heroic://launch/gog/1207658924"]);
    let warcraft = &found["launcher:battle-net/world-of-warcraft"];
    assert_eq!(device.start(warcraft), ("Battle.net".into(), words(&["--exec=launch WoW"])));
}

#[test]
fn what_cannot_be_read_is_told_and_the_rest_is_kept() {
    let device = Device::new("broken", Os::Linux);
    device.put("bin/heroic", "x");
    device.put("bin/lutris", "x");
    heroic(&device, ".config/heroic");
    let epic = device.put(".config/heroic/legendaryConfig/legendary/installed.json", "{ cut o");
    let lutris = device.put(".local/share/lutris/pga.db", "no database");
    let found = look(&device.places);
    assert_eq!(found.unread, [(Launcher::Heroic, epic), (Launcher::Lutris, lutris)]);
    assert_eq!(found.copies.len(), 5);
}

#[test]
fn nothing_read_leads_out_of_its_folder_or_runs_long() {
    let folder = Path::new("/a");
    for out in ["../b", "/b", "b/../../c", "C:\\b", "..\\b", "", "b:c"] {
        assert_eq!(inside(folder, out), None, "{out}");
    }
    assert_eq!(inside(folder, "b\\c.exe"), Some(folder.join("b/c.exe")));
    assert_eq!(clean(&"long ".repeat(500)).chars().count(), LONGEST_NAME);
    for bad in ["", "-x", "a b", "a&b", "a/b", "a%b", "a\"b"] {
        assert!(!plain_word(bad), "{bad}");
    }
    assert_eq!((seconds(f64::NAN, 1.0), seconds(-1.0, 1.0), seconds(1e30, 1.0), seconds(1.5, 60.0)), (0, 0, 0, 90));
    assert!(key_ok("lutris/5") && !key_ok("lutris/") && !key_ok("nobody/5") && !key_ok("lutris/a\nb"));
}

#[test]
fn a_file_larger_than_any_list_is_not_read() {
    let device = Device::new("large", Os::Linux);
    let path = device.put("large", "");
    std::fs::File::options().write(true).open(&path).unwrap().set_len(MOST_BYTES + 1).unwrap();
    assert!(read_file(&path, MOST_BYTES).is_err());
    assert!(read_file(&path, MOST_OF_A_LIBRARY).is_ok());
    assert!(read_file(&device.root, MOST_BYTES).is_err(), "a folder is no file");
    assert!(read_file(&device.root.join("none/none"), MOST_BYTES).unwrap().is_none());
}

#[test]
fn one_switch_turns_all_of_it_off() {
    let device = Device::new("switch", Os::Linux);
    heroic(&device, ".config/heroic");
    device.put("bin/heroic", "x");
    let platform = crate::Platform::preset("linux-x64-debian").unwrap();
    let web = std::sync::Arc::new(crate::demo::DemoHttp);
    let mut catalog = crate::Catalog::new(platform.clone(), web, crate::demo::index());
    assert_eq!(catalog.games_elsewhere(&device.places).copies.len(), 6);
    catalog.disabled = vec![SourceKind::Elsewhere];
    let found = catalog.games_elsewhere(&device.places);
    assert!(found.copies.is_empty() && found.unread.is_empty());
    let found = crate::Catalog::demo(platform).games_elsewhere(&device.places);
    let ids: Vec<String> = found.copies.iter().map(|copy| copy.id.to_string()).collect();
    assert_eq!(ids, ["elsewhere:heroic/windmill-line", "elsewhere:heroic/copperfin", "elsewhere:lutris/12"]);
}

/// Of a Windows whose administrator forbade `reg`: it is told, and what files say is shown.
#[test]
fn a_registry_that_may_not_be_read_is_told_of() {
    let mut device = Device::new("refused", Os::Windows);
    device.folder("games/row");
    let item = r#"{"AppName":"Sugar","CatalogNamespace":"0a1b","CatalogItemId":"77aa","DisplayName":"Lantern Row",
                   "InstallLocation":"HERE/games/row"}"#;
    device.put("shared/Epic/EpicGamesLauncher/Data/Manifests/1.item", device.said(item));
    device.places.registry = Registry::by(&device.root.join("no-reg"), &device.root.join("scratch"));
    let found = look(&device.places);
    let told: std::collections::BTreeSet<Launcher> = found.unread.iter().map(|(launcher, _)| *launcher).collect();
    use Launcher::*;
    let missing = [GogGalaxy, Ea, Ubisoft, BattleNet, Rockstar, Riot, LegacyGames, Xbox];
    assert_eq!(told, missing.into());
    assert!(found.unread.iter().any(|(_, key)| key.starts_with("HKEY_LOCAL_MACHINE\\SOFTWARE\\GOG.com")));
    assert_eq!(found.copies.iter().map(|copy| copy.name.as_str()).collect::<Vec<_>>(), ["Lantern Row"]);
}

/// The person may have a game of that number in their own Lutris, and Heroic would open.
#[test]
fn a_made_up_game_of_the_demos_starts_nothing_of_the_persons() {
    let device = Device::new("demo", Os::Linux);
    for launcher in ["lutris", "heroic"] {
        device.put(&format!("bin/{launcher}"), "");
    }
    let made_up = crate::demo::games::games_elsewhere();
    assert_eq!(made_up.len(), 3);
    for copy in made_up {
        let through = copy.through.unwrap();
        let nothing = Start::Program { program: "true".into(), args: vec![], folder: None };
        assert_eq!(start(&device.places, &through).unwrap(), nothing, "{}", copy.name);
        assert!(why_not(&device.places, &through).is_none());
    }
}
