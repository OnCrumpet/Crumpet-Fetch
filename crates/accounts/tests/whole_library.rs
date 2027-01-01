//! Every game on a device, found where programs really keep them: `my_games::everything_here`
//! looks that up itself, by the person's home folder. So this is a program of its own, with a
//! home folder of its own, and one test.
#![cfg(target_os = "linux")]

use crumpet_fetch::account::{EpicAccount, EpicGame, GogAccount, SteamAccount};
use crumpet_fetch::catalog::Catalog;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::elsewhere::Launcher;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::library::{InstalledApp, Library};
use crumpet_fetch::model::{AppId, AppSummary};
use crumpet_fetch::parental::Policy;
use crumpet_fetch::platform::Platform;
use crumpet_fetch::retro::kept::Kept;
use crumpet_fetch_accounts::my_games::{everything_here, Everything};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Steam and GOG, each answering about one game.
struct Stores;

impl Http for Stores {
    fn get(&self, url: &str) -> Result<String> {
        match url {
            url if url.starts_with("https://api.gog.com/") => {
                Ok(r#"[{"id":9,"title":"Brass Tide","game_type":"game"}]"#.into())
            }
            _ => Err(Error::Status { code: 503, url: url.into() }),
        }
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.into()))
    }
}

struct Home(PathBuf);

impl Home {
    fn put(&self, path: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Steam's shortcuts, in the way it keeps them.
fn shortcuts(all: &[(&str, &Path)]) -> Vec<u8> {
    let text = |key: &str, value: &str| format!("\u{1}{key}\0{value}\0").into_bytes();
    let mut said = b"\0shortcuts\0".to_vec();
    for (at, (name, program)) in all.iter().enumerate() {
        said.extend(format!("\0{at}\0").bytes());
        said.extend([b"\x02appid\0".as_slice(), &[at as u8 + 1, 2, 3, 0x84]].concat());
        said.extend(text("AppName", name));
        said.extend(text("Exe", &format!("\"{}\"", program.display())));
        said.push(8);
    }
    said.extend(b"\x08\x08");
    said
}

fn names(all: &Everything) -> Vec<&str> {
    all.games.iter().map(|game| game.name()).collect()
}

#[test]
fn every_game_on_the_device_and_in_the_accounts_is_in_one_library() {
    let home = Home(std::env::temp_dir().join(format!("crumpet-whole-library-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&home.0);
    std::fs::create_dir_all(&home.0).unwrap();
    std::env::set_var("HOME", &home.0);
    for var in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_DATA_DIRS"] {
        std::env::remove_var(var);
    }

    // Steam: an installed game, one in a second folder, how long each was played, and what the
    // account added by hand, one of which is what Crumpet installed. Another account used Steam last.
    let manifest = |id: u32, name: &str| {
        format!("\"AppState\"\n{{\n\"appid\"\t\"{id}\"\n\"name\"\t\"{name}\"\n\"StateFlags\"\t\"4\"\n}}\n")
    };
    let steam = ".local/share/Steam";
    home.put(&format!("{steam}/steamapps/appmanifest_620.acf"), manifest(620, "Glasswing"));
    home.put("second/steamapps/appmanifest_621.acf", manifest(621, "Moss"));
    let second = home.0.join("second");
    home.put(
        &format!("{steam}/steamapps/libraryfolders.vdf"),
        format!("\"libraryfolders\"\n{{\n\"1\"\n{{\n\"path\"\t\"{}\"\n}}\n}}\n", second.display()),
    );
    let tool = home.put("games/tide", "x");
    let kite = home.put("Applications/itch/kite/start.sh", "x");
    for (account, name) in [("7", "Ada's Tide"), ("8", "Another's Tide")] {
        home.put(
            &format!("{steam}/userdata/{account}/config/shortcuts.vdf"),
            shortcuts(&[(name, &tool), ("Kite by hand", &kite)]),
        );
        home.put(
            &format!("{steam}/userdata/{account}/config/localconfig.vdf"),
            "\"UserLocalConfigStore\"\n{\n\"Software\"\n{\n\"Valve\"\n{\n\"Steam\"\n{\n\"apps\"\n{\n\"620\"\n{\n\"LastPlayed\"\t\"1700000000\"\n\"Playtime\"\t\"90\"\n}\n}\n}\n}\n}\n}\n",
        );
    }
    home.put("bin/steam", "x");

    // Heroic: one of its own, one whose name says it is for adults, and a list that is broken.
    let quiet = home.put("games/quiet.exe", "x");
    let one = |key: &str, title: &str, program: &Path| {
        format!(
            r#"{{"app_name":"{key}","title":"{title}","is_installed":true,"install":{{"executable":"{}"}}}}"#,
            program.display()
        )
    };
    let games = [one("q", "Quiet Bay", &quiet), one("h", "Hentai Bay", &quiet)];
    home.put(".config/heroic/sideload_apps/library.json", format!(r#"{{"games":[{}]}}"#, games.join(",")));
    home.put(".config/heroic/legendaryConfig/legendary/installed.json", "broken");
    home.put("bin/heroic", "x");

    // The person's own, and RetroArch, which knows how long one was played.
    home.put("bin/retroarch", "x");
    let retroarch = ".config/retroarch";
    // (Said, since the system may have one with cores of its own.)
    let cores = home.0.join(retroarch).join("cores");
    let said = format!("libretro_directory = \"{0}\"\nlibretro_info_path = \"{0}\"\n", cores.display());
    home.put(&format!("{retroarch}/retroarch.cfg"), said);
    home.put(&format!("{retroarch}/cores/snes9x_libretro.so"), "x");
    home.put(
        &format!("{retroarch}/cores/snes9x_libretro.info"),
        "corename = \"Snes9x\"\nsupported_extensions = \"sfc\"\ndatabase = \"Nintendo - Super Nintendo Entertainment System\"\n",
    );
    home.put(&format!("{retroarch}/playlists/logs/Snes9x/Lantern Reach.lrtl"), r#"{"runtime":"2:00:00"}"#);
    home.put("own/snes/Lantern Reach.sfc", "x");
    home.put("own/snes/Hentai Nights.sfc", "x");

    let dirs = Dirs {
        programs: vec![home.0.join("bin")],
        config: home.0.join(".config/crumpet"),
        cache: home.0.join(".cache/crumpet"),
        menu: home.0.join(".local/share/applications"),
        flatpak_roots: Vec::new(),
        ..Dirs::for_current_user()
    };
    let mut installed = InstalledApp::new(
        &AppSummary::new(AppId::parse("itch:quill/kite").unwrap(), "Kite".to_string()),
        "1",
        "",
        "",
        1,
    );
    installed.path = Some(kite.display().to_string());
    let orchard = EpicGame { app: "o".into(), namespace: "bb22".into(), title: "Orchard".into(), ..Default::default() };
    // (Steam's own long number of the account whose folder is 7.)
    let steamid = (76_561_197_960_265_728u64 + 7).to_string();
    let library = Library {
        steam: Some(SteamAccount { steamid, ..Default::default() }),
        gog: Some(GogAccount { user: "2".into(), owned: vec![9] }),
        epic: Some(EpicAccount { name: "Ada".into(), owned: vec![orchard] }),
        library: vec![installed],
        ..Library::default()
    };
    let mut kept = Kept::default();
    kept.add(&home.0.join("own"));

    let platform = Platform::preset("linux-x64-debian").unwrap();
    let mut catalog = Catalog::with_sources(platform.clone(), Arc::new(Stores), Vec::new(), Default::default());
    let here = catalog.players(&dirs);
    let all = everything_here(&catalog, &dirs, &library, &kept, &here, &|| true);
    let everything = [
        "Ada's Tide",
        "Brass Tide",
        "Glasswing",
        "Hentai Bay",
        "Hentai Nights",
        "Kite",
        "Lantern Reach",
        "Moss",
        "Orchard",
        "Quiet Bay",
    ];
    assert_eq!(names(&all), everything);
    let game = |name: &str| all.games.iter().find(|game| game.name() == name).unwrap();
    assert_eq!((game("Glasswing").played(), game("Glasswing").last()), (90 * 60, 1_700_000_000));
    assert_eq!(game("Lantern Reach").played(), 2 * 3600);
    assert!(game("Moss").installed() && game("Kite").installed() && !game("Orchard").installed());
    assert!(all.unread.iter().any(|(launcher, _)| *launcher == Launcher::Heroic), "{:?}", all.unread);

    catalog.parental = Policy { family_mode: true, ..Policy::default() };
    let family = everything_here(&catalog, &dirs, &library, &kept, &here, &|| true);
    let fit: Vec<&str> = everything.into_iter().filter(|name| !name.contains("Hentai")).collect();
    assert_eq!(names(&family), fit);

    // The demo shows nothing of all that.
    let demo = Catalog::demo(platform);
    let made_up = everything_here(&demo, &dirs, &Library::default(), &kept, &here, &|| true);
    assert!(made_up.unread.is_empty());
    for name in everything.into_iter().filter(|name| *name != "Lantern Reach") {
        assert!(!names(&made_up).contains(&name), "{name}: {:?}", names(&made_up));
    }
}
