use super::super::tests::Folder;
use super::super::{look_at_all, MORE, SYSTEMS};
use super::*;
use std::os::unix::fs::PermissionsExt;

/// A device made up in a folder.
struct Device(Folder);

impl Device {
    fn new(name: &str) -> Device {
        Device(Folder::new(name))
    }

    /// A file that can be run.
    fn program(&self, file: &str) -> PathBuf {
        let path = self.0.put(file, b"");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn here(&self, on: On) -> Here {
        let [home, config, root, bin] = ["home", "home/.config", "root", "bin"].map(|name| self.0 .0.join(name));
        let roots = [self.0 .0.join("flatpak")];
        let programs = [bin];
        let apps = [self.0 .0.join("apps")];
        let usual = retroarch::Places {
            home: &home,
            config: &config,
            flatpak_roots: &roots,
            flatpak: Path::new("/usr/bin/flatpak"),
            programs: &programs,
            root: &root,
        };
        let places = emulators::Places { usual, apps: &apps };
        Here { retroarch: RetroArch::find_on(on, &places.usual), emulators: emulators::find_on(on, &places) }
    }

    fn start(&self, game: &Found) -> Result<Start, Missing> {
        self.here(On::Linux).start_on(Some(On::Linux), &Kept::default(), game, true)
    }
}

/// The one game this file is, in a folder of games.
fn game(games: &Folder, file: &str, holds: &[u8]) -> Found {
    let path = games.put(file, holds);
    let shelf = look_at_all(std::slice::from_ref(&games.0));
    shelf.games.into_iter().find(|game| path.starts_with(&game.path)).unwrap()
}

#[test]
fn each_program_is_handed_a_game_in_its_own_words() {
    let device = Device::new("words");
    let games = Folder::new("words-games");
    let all = [
        ("dolphin-emu", "gc/Tide.rvz", "--batch --config Dolphin.Display.Fullscreen=True --exec @"),
        ("pcsx2-qt", "ps2/Tide.iso", "-batch -fullscreen -- @"),
        ("rpcs3", "ps3/Tide/PS3_GAME/USRDIR/EBOOT.BIN", "--no-gui --fullscreen @"),
        ("PPSSPPSDL", "psp/Tide.cso", "--fullscreen @"),
        ("melonDS", "nds/Tide.nds", "--fullscreen @"),
        ("azahar", "3ds/Tide.cci", "-f @"),
        ("cemu", "wiiu/Tide.wua", "-f -g @"),
        ("xemu", "xbox/Tide.iso", "-full-screen -dvd_path @"),
        ("flycast", "dreamcast/Tide.gdi", "-config window:fullscreen=yes @"),
        ("dosbox", "dos/Tide/TIDE.EXE", "-exit -fullscreen @"),
        ("duckstation-qt", "psx/Tide.chd", "-batch -fullscreen -- @"),
        ("mgba-qt", "gba/Tide.gba", "-f @"),
        ("ares", "n64/Tide.z64", "--no-file-prompt --fullscreen --system Nintendo_64 @"),
        ("mesen", "snes/Tide.sfc", "--fullscreen @"),
    ];
    for (program, file, words) in all {
        let program = device.program(&format!("bin/{program}"));
        let game = game(&games, file, b"");
        let start = device.start(&game).unwrap();
        let whole = games.0.join(file).display().to_string();
        let words: Vec<String> = words.split(' ').map(|word| word.replace('_', " ").replace('@', &whole)).collect();
        let words = words.iter().map(|word| word.replace("-dvd path", "-dvd_path")).collect::<Vec<_>>();
        assert_eq!((start.program, start.args), (program.clone(), words), "{file}");
        std::fs::remove_file(program).unwrap();
        assert!(device.start(&game).is_err());
    }
}

#[test]
fn arcade_games_and_scummvms_are_named_by_a_word_beside_their_folder() {
    let device = Device::new("byword");
    let games = Folder::new("byword-games");
    device.program("root/usr/games/mame");
    device.program("root/usr/games/scummvm");
    let at = |name: &str| games.0.join(name).display().to_string();
    let start = device.start(&game(&games, "arcade/harbour.zip", b"")).unwrap();
    assert_eq!(start.args, ["-skip_gameinfo", "-rompath", &at("arcade"), "harbour"]);
    let moss = game(&games, "scummvm/Moss Row/MOSS.000", b"");
    let place = format!("--path={}", at("scummvm/Moss Row"));
    assert_eq!(device.start(&moss).unwrap().args, ["--fullscreen", &place, "--auto-detect"]);
    let salt = game(&games, "scummvm/Salt/salt.scummvm", b"scumm:salt\n");
    let place = format!("--path={}", at("scummvm/Salt"));
    assert_eq!(device.start(&salt).unwrap().args, ["--fullscreen", &place, "scumm:salt"]);
    // What is written there is a word, and never an option.
    for bad in ["--config=/tmp/else", "--version", "two words", "", "a/b"] {
        games.put("scummvm/Salt/salt.scummvm", bad.as_bytes());
        assert_eq!(device.start(&salt).unwrap().args[2], "--auto-detect", "{bad}");
    }
    // MAME would read two folders out of this.
    let odd = game(&games, "arcade; more/arcade/tide.zip", b"");
    assert!(matches!(device.start(&odd), Err(Missing::Program { .. } | Missing::Unread { .. })));
}

#[test]
fn a_program_from_flathub_is_shown_the_folder_it_could_not_read() {
    let device = Device::new("flathub");
    let games = Folder::new("flathub-games");
    for app in ["org.DolphinEmu.dolphin-emu", "net.pcsx2.PCSX2", "net.kuribo64.melonDS"] {
        std::fs::create_dir_all(device.0 .0.join("flatpak/app").join(app)).unwrap();
    }
    let start = device.start(&game(&games, "gc/a:b/Tide.iso", b"")).unwrap();
    let shown = format!("--filesystem={}/gc/a\\:b", games.0.display());
    assert_eq!(start.program, Path::new("/usr/bin/flatpak"));
    assert_eq!(start.args[..3], ["run", &shown, "org.DolphinEmu.dolphin-emu"]);
    // It reads everything as it is.
    let start = device.start(&game(&games, "ps2/Tide.iso", b"")).unwrap();
    assert_eq!(start.args[..3], ["run", "net.pcsx2.PCSX2", "-batch"]);
    // It reads the home folder, and nothing else.
    let start = device.start(&game(&games, "nds/Tide.nds", b"")).unwrap();
    assert_eq!(start.args[1], format!("--filesystem={}/nds", games.0.display()));
    let home = Folder(device.0 .0.join("home/games"));
    let start = device.start(&game(&home, "nds/Tide.nds", b"")).unwrap();
    assert_eq!(start.args[1], "net.kuribo64.melonDS");
}

#[test]
fn a_disc_in_several_files_is_handed_over_as_each_program_opens_it() {
    let device = Device::new("disc");
    let games = Folder::new("disc-games");
    device.program("bin/pcsx2-qt");
    device.program("bin/flycast");
    // PCSX2 opens no .cue, and Flycast no .m3u.
    let cue = b"FILE \"Tide.bin\" BINARY\n  TRACK 01 MODE2/2352";
    games.put("ps2/Tide.bin", b"");
    let tide = game(&games, "ps2/Tide.cue", cue);
    assert!(tide.path.ends_with("Tide.cue"));
    assert_eq!(device.start(&tide).unwrap().args.last().unwrap(), &games.0.join("ps2/Tide.bin").display().to_string());
    games.put("dreamcast/.discs/Kite 1.cue", b"FILE \"Kite 1.bin\" BINARY");
    games.put("dreamcast/.discs/Kite 1.bin", b"");
    let kite = game(&games, "dreamcast/Kite.m3u", b".discs/Kite 1.cue\n.discs/Kite 2.cue\n");
    // The second disc is not there: said before anything is started.
    let why = device.start(&kite).unwrap_err();
    assert_eq!(why, Missing::Parts(vec!["Kite 2.cue".into()]));
    assert_eq!(why.words(), "Files of this game are missing: Kite 2.cue.");
    games.put("dreamcast/.discs/Kite 2.cue", b"FILE \"Kite 1.bin\" BINARY");
    let first = games.0.join("dreamcast/.discs/Kite 1.cue").display().to_string();
    assert_eq!(device.start(&kite).unwrap().args.last(), Some(&first));
    // A list never leads out of its folder.
    games.put("Else.bin", b"");
    let out = game(&games, "ps2/Out.cue", b"FILE \"../Else.bin\" BINARY");
    assert_eq!(device.start(&out).unwrap_err(), Missing::Parts(vec!["Else.bin".into()]));
    // And a list that names itself comes to an end.
    let ring = Found { path: games.put("dreamcast/Ring.m3u", b"Ring.m3u\n"), ..kite.clone() };
    assert!(device.start(&ring).is_err());
    std::fs::remove_file(&tide.path).unwrap();
    assert_eq!(device.start(&tide).unwrap_err(), Missing::Parts(vec!["Tide.cue".into()]));
}

#[test]
fn the_persons_choice_comes_first_then_what_the_game_was_played_in() {
    let device = Device::new("order");
    let games = Folder::new("order-games");
    let tide = game(&games, "gba/Tide.gba", b"");
    let base = "home/.config/retroarch";
    for (key, name) in [("mgba", "mGBA"), ("vbam", "VBA-M")] {
        let note = format!(
            "database = \"Nintendo - Game Boy Advance\"\nsupported_extensions = \"gba\"\ncorename = \"{name}\"\n"
        );
        device.0.put(&format!("{base}/cores/{key}_libretro.info"), note.as_bytes());
    }
    device.0.put(&format!("{base}/cores/mgba_libretro.so"), b"");
    for program in ["retroarch", "mgba-qt", "ares"] {
        device.program(&format!("bin/{program}"));
    }
    let on = |kept: &Kept| device.here(On::Linux).start_on(Some(On::Linux), kept, &tide, false).unwrap();
    let mut kept = Kept::default();
    let first = on(&kept);
    assert_eq!((first.id, first.note.as_str()), (RETROARCH, ""));
    let all: Vec<_> = device.here(On::Linux).choices(&kept, &tide).into_iter().map(|one| (one.id, one.now)).collect();
    assert_eq!(all, [(RETROARCH, true), ("mgba", false), ("ares", false)], "ares asks for a file");
    kept.choose("gba", Some("mgba"));
    assert_eq!(on(&kept).id, "mgba");
    kept.choose(tide.path.to_str().unwrap(), Some("ares"));
    let ares = on(&kept);
    assert_eq!(ares.id, "ares");
    assert!(ares.note.starts_with("If it does not start: ares asks for files"), "{}", ares.note);
    // One that is gone, or was never known, is passed over.
    kept.choose(tide.path.to_str().unwrap(), Some("glasswing"));
    assert_eq!(on(&kept).id, "mgba");

    // DuckStation, made for that console, comes first; but not before saves in RetroArch.
    let orbit = game(&games, "psx/Orbit.chd", b"");
    let note = "database = \"Sony - PlayStation\"\nsupported_extensions = \"chd\"\ncorename = \"Beetle PSX\"\n";
    device.0.put(&format!("{base}/cores/mednafen_psx_libretro.info"), note.as_bytes());
    device.0.put(&format!("{base}/cores/mednafen_psx_libretro.so"), b"");
    device.program("bin/duckstation-qt");
    let on = || device.here(On::Linux).start_on(Some(On::Linux), &Kept::default(), &orbit, false).unwrap().id;
    assert_eq!(on(), RETROARCH, "it asks for no files");
    device.0.put(
        &format!("{base}/cores/mednafen_psx_libretro.info"),
        format!("{note}firmware_count = 1\nfirmware0_path = \"one.bin\"\n").as_bytes(),
    );
    assert_eq!(on(), "duckstation");
    device.0.put(&format!("{base}/playlists/logs/Beetle PSX/Orbit.lrtl"), b"{\"runtime\": \"0:10:00\"}");
    assert_eq!(on(), RETROARCH);
}

#[test]
fn files_from_the_console_are_said_to_be_missing_only_where_they_are() {
    let device = Device::new("lacks");
    let games = Folder::new("lacks-games");
    device.program("bin/pcsx2-qt");
    let tide = game(&games, "ps2/Tide.iso", b"");
    let bios = device.0 .0.join("home/.config/PCSX2/bios");
    let note = device.start(&tide).unwrap().note;
    assert!(note.contains("has none yet") && note.ends_with(&format!("{}.", bios.display())), "{note}");
    device.0.put("home/.config/PCSX2/bios/mine.bin", b"");
    assert_eq!(device.start(&tide).unwrap().note, "");
    device.0.put("home/.config/PCSX2/inis/PCSX2.ini", b"[Folders]\nBios = /nowhere/else\n");
    assert!(device.start(&tide).unwrap().note.contains("/nowhere/else"));

    device.program("bin/xemu");
    let kite = game(&games, "xbox/Kite.iso", b"");
    assert!(device.start(&kite).unwrap().note.contains("has none yet"));
    let file = device.0.put("home/mine", b"").display().to_string();
    let said = format!("[sys.files]\nbootrom_path = '{file}'\nflashrom_path = \"{file}\"\nhdd_path = '{file}'\n");
    device.0.put("home/.local/share/xemu/xemu/xemu.toml", said.as_bytes());
    assert_eq!(device.start(&kite).unwrap().note, "");
}

#[test]
fn what_is_missing_is_named_with_what_to_install() {
    let device = Device::new("missing");
    let games = Folder::new("missing-games");
    let get = |device: &Device, on: On, game: &Found| {
        let why = device.here(on).start_on(Some(on), &Kept::default(), game, true).unwrap_err();
        why.get().map(|get| get.app.to_string())
    };
    let tide = game(&games, "gc/Tide.iso", b"");
    let why = device.start(&tide).unwrap_err();
    assert_eq!(why.words(), "Dolphin plays GameCube games, and is not on this device yet.");
    assert_eq!(get(&device, On::Linux, &tide).as_deref(), Some("flathub:org.DolphinEmu.dolphin-emu"));
    let phone = device.here(On::Linux).start_on(None, &Kept::default(), &tide, true).unwrap_err();
    assert_eq!(phone.words(), "No program that plays GameCube games is known for this device.");

    // Every system has something on Linux, and what it is can be asked for by its id.
    for system in SYSTEMS.iter().chain(MORE) {
        let ending = system.endings.iter().chain(system.shared).copied().next().unwrap_or("zip");
        let path = games.put(&format!("every/{}.{ending}", system.key), b"");
        let one = Found { path, system, name: "Tide".into() };
        let app = get(&device, On::Linux, &one).unwrap_or_else(|| panic!("nothing for {}", system.name));
        assert!(AppId::parse(&app).is_some(), "{app}");
        assert!(!app.contains("DuckStation"));
        for on in [On::Windows, On::Mac] {
            assert!(get(&device, on, &one).is_none_or(|app| AppId::parse(&app).is_some()));
        }
    }

    // RetroArch without a core: which one, never one whose licence is not free, and a
    // program that needs none.
    device.program("bin/retroarch");
    let kite = game(&games, "snes/Kite.sfc", b"");
    let Err(Missing::Core { core, get: Some(other), .. }) = device.start(&kite) else { panic!() };
    assert_eq!((core, other.id), ("bsnes", "ares"));
    let deep = game(&games, "32x/Deep.32x", b"");
    assert!(matches!(device.start(&deep), Err(Missing::Program { get: Some(get), .. }) if get.id == "ares"));
    // Those are used where they are.
    device.0.put("home/.config/retroarch/cores/picodrive_libretro.so", b"");
    assert_eq!(device.start(&deep).unwrap().id, RETROARCH);
}

#[test]
fn which_program_starts_a_folder_is_asked_and_kept() {
    let device = Device::new("which");
    let games = Folder::new("which-games");
    device.program("bin/dosbox");
    games.put("dos/Ember/TWO.EXE", b"");
    let ember = game(&games, "dos/Ember/ONE.EXE", b"");
    let why = device.start(&ember).unwrap_err();
    assert_eq!(why, Missing::Which(vec!["ONE.EXE".into(), "TWO.EXE".into()]));
    let mut kept = Kept::default();
    let key = ember.path.to_str().unwrap().to_string();
    let start = |kept: &Kept| device.here(On::Linux).start_on(Some(On::Linux), kept, &ember, true);
    kept.files.insert(key.clone(), "TWO.EXE".into());
    assert!(start(&kept).unwrap().args.last().unwrap().ends_with("/dos/Ember/TWO.EXE"));
    // Only one of those in it.
    kept.files.insert(key, "../../../bin/dosbox".into());
    assert_eq!(start(&kept).unwrap_err(), why);
}

#[test]
fn programs_are_found_where_each_system_keeps_them() {
    let device = Device::new("places");
    let ids = |on: On| device.here(on).emulators.iter().map(|one| one.emulator.id).collect::<Vec<_>>();
    // An AppImage by how its name begins; not KDE's file manager, and not another
    // program whose name goes on.
    device.program("apps/PCSX2-v2.4.0-linux-appimage-x64-Qt.AppImage");
    device.program("apps/pcsx2-v2.6.0-linux-appimage-x64-Qt.AppImage");
    device.program("apps/aresolve-1.0.AppImage");
    device.program("apps/dolphin-25.12-x86_64.AppImage");
    device.program("bin/dolphin");
    device.0.put("apps/mGBA-0.10.5.appimage", b"");
    assert_eq!(ids(On::Linux), ["pcsx2"], "and mGBA's may not be run");

    device.0.put("apps/PCSX2/pcsx2-qt.exe", b"");
    device.program("bin/xemu.exe");
    assert_eq!(ids(On::Windows), ["pcsx2", "xemu"]);

    device.0.put("apps/CEmu.app/Contents/MacOS/CEmu", b"");
    device.0.put("apps/ares.app/Contents/MacOS/ares", b"");
    assert_eq!(ids(On::Mac), ["ares"], "CEmu is a calculator's");
    let games = Folder::new("places-games");
    let tide = game(&games, "nes/Tide.nes", b"");
    let start = device.here(On::Mac).start_on(Some(On::Mac), &Kept::default(), &tide, false).unwrap();
    let app = device.0 .0.join("apps/ares.app").display().to_string();
    assert_eq!(start.program, Path::new("/usr/bin/open"));
    assert_eq!(start.args[..5], ["-W", "-n", "-a", &app, "--args"]);
    assert_eq!(start.args[5..8], ["--no-file-prompt", "--system", "Famicom"]);
}

#[test]
fn the_list_of_programs_holds_together() {
    let mut ids = std::collections::HashSet::from([RETROARCH]);
    for one in &EMULATORS {
        assert!(ids.insert(one.id), "{}", one.id);
        for system in SYSTEMS.iter().chain(MORE).filter(|system| one.plays(system.key)) {
            let opens =
                |ending: &&str| one.opens(&Found { path: format!("/x.{ending}").into(), system, name: String::new() });
            let mut endings = system.endings.iter().chain(system.shared);
            assert!(endings.any(opens) || system.key == "arcade", "{} {}", one.id, system.key);
        }
    }
    let known = |key: &str| super::super::system(key).is_some();
    assert!(SYSTEMS.iter().chain(MORE).all(|system| known(system.key)));
    assert!(emulator(MANY_SYSTEMS).is_some());
}
