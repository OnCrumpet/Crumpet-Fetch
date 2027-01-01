use super::super::tests::Folder;
use super::super::{look_at_all, MORE, SYSTEMS};
use super::*;

/// A device made up in a folder.
struct Device(Folder);

impl Device {
    fn new(name: &str) -> Device {
        Device(Folder::new(name))
    }

    /// A file that can be run.
    fn program(&self, file: &str) -> PathBuf {
        let path = self.0.put(file, b"");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    /// RetroArch, with a core for discs of the PlayStation.
    fn put_core(&self) {
        self.program("bin/retroarch");
        let note = b"database = \"Sony - PlayStation\"\nsupported_extensions = \"toc\"\ncorename = \"Beetle PSX\"\n";
        self.0.put("home/.config/retroarch/cores/mednafen_psx_libretro.info", note);
        self.0.put("home/.config/retroarch/cores/mednafen_psx_libretro.so", b"");
    }

    fn here(&self, on: On) -> Here {
        let [home, config, root, bin] = ["home", "home/.config", "root", "bin"].map(|name| self.0.at(name));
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
        Here {
            retroarch: RetroArch::find_on(on, &places.usual),
            emulators: emulators::find_on(on, &places),
            ..Here::default()
        }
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
        let whole = games.at(file).display().to_string();
        let words: Vec<String> = words.split(' ').map(|word| word.replace('_', " ").replace('@', &whole)).collect();
        let words = words.iter().map(|word| word.replace("-dvd path", "-dvd_path")).collect::<Vec<_>>();
        // (Windows takes both lines between the parts of a path.)
        let line = |words: Vec<String>| words.join(" ").replace('\\', "/");
        assert_eq!((start.program, start.args.len()), (program.clone(), words.len()), "{file}");
        assert_eq!(line(start.args), line(words), "{file}");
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
    let at = |name: &str| games.at(name).display().to_string();
    let start = device.start(&game(&games, "arcade/harbour.zip", b"")).unwrap();
    assert_eq!(start.args, ["-skip_gameinfo", "-rompath", &at("arcade"), "harbour"]);
    let moss = game(&games, "scummvm/Moss Row/MOSS.000", b"");
    let place = format!("--path={}", at("scummvm/Moss Row"));
    assert_eq!(device.start(&moss).unwrap().args, ["--fullscreen", &place, "--auto-detect"]);
    let salt = game(&games, "scummvm/Salt/salt.scummvm", b"scumm:salt\n");
    let place = format!("--path={}", at("scummvm/Salt"));
    assert_eq!(device.start(&salt).unwrap().args, ["--fullscreen", &place, "scumm:salt"]);
    // What is written there is a word, and never an option.
    let long = "a".repeat(100) + " b";
    for bad in ["--config=/tmp/else", "--version", "two words", "", "a/b"] {
        games.put("scummvm/Salt/salt.scummvm", bad.as_bytes());
        assert_eq!(device.start(&salt).unwrap().args[2], "--auto-detect", "{bad}");
    }
    // Only the beginning of it is read.
    games.put("scummvm/Salt/salt.scummvm", long.as_bytes());
    assert_eq!(device.start(&salt).unwrap().args[2], long[..100]);
}

#[test]
fn mame_is_never_handed_what_it_takes_for_something_else() {
    let device = Device::new("mame");
    let games = Folder::new("mame-games");
    device.program("root/usr/games/mame");
    device.program("apps/MAME/mame.exe");
    let starts = |on: On, file: &str| {
        let game = game(&games, file, b"");
        let start = device.here(on).start_on(Some(on), &Kept::default(), &game, true);
        if let Err(why) = &start {
            // (It is not for its ending that MAME does not start it.)
            assert!(!why.words().contains(".zip"), "{}", why.words());
        }
        start.is_ok()
    };
    for on in [On::Linux, On::Windows] {
        assert!(starts(on, "arcade/tide.zip"));
        // It would read two folders out of this, and an option that writes a file.
        assert!(!starts(on, "one; two/arcade/tide.zip"));
        assert!(!starts(on, "arcade/-createconfig.zip"));
    }
    // The system's own names for something, which each has its way to write.
    assert!(!starts(On::Linux, "$HOME/arcade/tide.zip") && starts(On::Windows, "$HOME/arcade/tide.zip"));
    assert!(!starts(On::Windows, "%TEMP%/arcade/tide.zip") && starts(On::Linux, "%TEMP%/arcade/tide.zip"));
    // The same where RetroArch is here, and has no core for it.
    device.program("bin/retroarch");
    assert!(!starts(On::Linux, "arcade/-createconfig.zip"));
}

#[test]
#[cfg(unix)] // (Flathub is Linux' alone, and so are such names.)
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
    // Of a link in the home folder it would see that there is one, and nothing in it.
    let shown = |start: Start| {
        let shown = start.args.iter().filter_map(|arg| Some(PathBuf::from(arg.strip_prefix("--filesystem=")?)));
        shown.collect::<Vec<_>>()
    };
    let real = games.put("disk/Kite.nds", b"");
    std::os::unix::fs::symlink(real.parent().unwrap(), home.at("nds/more")).unwrap();
    let kite = Found { path: home.at("nds/more/Kite.nds"), ..game(&home, "nds/Tide.nds", b"") };
    assert_eq!(shown(device.start(&kite).unwrap()), [games.at("disk")]);
    std::os::unix::fs::symlink(&real, home.at("nds/Kite.nds")).unwrap();
    let kite = Found { path: home.at("nds/Kite.nds"), ..kite };
    assert_eq!(shown(device.start(&kite).unwrap()), std::slice::from_ref(&real));
    // One that is shown nothing by itself is shown both ends.
    let kite = game(&home, "gc/Kite.iso", b"");
    std::os::unix::fs::symlink(real.parent().unwrap(), home.at("gc/more")).unwrap();
    let kite = Found { path: home.at("gc/more/Kite.nds").with_file_name("Far.iso"), ..kite };
    games.put("disk/Far.iso", b"");
    assert_eq!(shown(device.start(&kite).unwrap()), [home.at("gc/more"), games.at("disk")]);
    // And where the home folder itself is behind a link, what is in it is seen.
    std::fs::rename(device.0.at("home"), device.0.at("far")).unwrap();
    std::os::unix::fs::symlink(device.0.at("far"), device.0.at("home")).unwrap();
    assert_eq!(shown(device.start(&game(&home, "nds/Tide.nds", b"")).unwrap()), [] as [PathBuf; 0]);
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
    assert_eq!(device.start(&tide).unwrap().args.last().unwrap(), &games.at("ps2/Tide.bin").display().to_string());
    games.put("dreamcast/.discs/Kite 1.cue", b"FILE \"Kite 1.bin\" BINARY");
    games.put("dreamcast/.discs/Kite 1.bin", b"");
    let kite = game(&games, "dreamcast/Kite.m3u", b".discs/Kite 1.cue\n.discs/Kite 2.cue\n");
    // The second disc is not there: said before anything is started.
    let why = device.start(&kite).unwrap_err();
    assert_eq!(why, Missing::Parts(vec!["Kite 2.cue".into()]));
    assert_eq!(why.words(), "Files of this game are missing: Kite 2.cue.");
    games.put("dreamcast/.discs/Kite 2.cue", b"FILE \"Kite 1.bin\" BINARY");
    let first = games.at("dreamcast/.discs/Kite 1.cue");
    assert_eq!(Path::new(device.start(&kite).unwrap().args.last().unwrap()), first);
    // A list never leads out of its folder: what is there is not handed over, nor said to
    // be missing, as it was not looked for. Flycast reads the list itself.
    games.put("Else.bin", b"");
    let out = game(&games, "ps2/Out.cue", b"FILE \"../Else.bin\" BINARY");
    assert!(matches!(device.start(&out), Err(Missing::Program { .. } | Missing::Unread { .. })));
    let out = game(&games, "dreamcast/Out.cue", b"FILE \"../Else.bin\" BINARY");
    assert_eq!(device.start(&out).unwrap().args.last(), Some(&out.path.display().to_string()));
    // And a list that names itself comes to an end.
    let ring = Found { path: games.put("dreamcast/Ring.m3u", b"Ring.m3u\n"), ..kite.clone() };
    assert!(device.start(&ring).is_err());
    std::fs::remove_file(&tide.path).unwrap();
    assert_eq!(device.start(&tide).unwrap_err(), Missing::Parts(vec!["Tide.cue".into()]));
}

#[test]
fn a_list_that_names_itself_over_and_over_is_read_once() {
    let device = Device::new("ring");
    let games = Folder::new("ring-games");
    device.program("bin/pcsx2-qt");
    device.program("bin/flycast");
    let lines = "Ring.m3u\n./Ring.m3u\n".repeat(20_000) + "Tide.bin\n";
    let tide = game(&games, "dreamcast/Tide.gdi", b"");
    let ring = Found { path: games.put("dreamcast/Ring.m3u", lines.as_bytes()), ..tide };
    let begun = std::time::Instant::now();
    assert!(device.start(&ring).is_err());
    // (Read again for each line it would be hours; and there is an end to it.)
    let made = |lines: String| emulators::made_of(&games.put("dreamcast/Ring.m3u", lines.as_bytes())).len();
    assert_eq!((made("Ring.m3u\n".repeat(3)), made("Tide.gdi\n".repeat(5000))), (3, 2000));
    for list in ["One", "Two"] {
        games.put(&format!("dreamcast/{list}.m3u"), "Tide.gdi\n".repeat(1500).as_bytes());
    }
    assert_eq!(made("One.m3u\nTwo.m3u\n".into()), 2000);
    // (Also of a list whose lines all lead elsewhere, and so count for nothing.)
    assert_eq!(
        super::super::parts(&games.put("dreamcast/Far.m3u", "../Tide.gdi\n".repeat(5000).as_bytes())).len(),
        2000
    );
    assert!(begun.elapsed() < std::time::Duration::from_secs(20), "{:?}", begun.elapsed());
}

#[test]
fn a_file_that_is_missing_is_named_once() {
    let device = Device::new("once");
    let games = Folder::new("once-games");
    device.program("bin/duckstation-qt");
    let tracks = b"FILE \"d.bin\" BINARY\n  TRACK 01 MODE2/2352\nFILE \"d.bin\" BINARY\n  TRACK 02 AUDIO\nFILE \"e.bin\" BINARY\n";
    let tide = game(&games, "psx/Tide.cue", tracks);
    assert_eq!(device.start(&tide).unwrap_err().words(), "Files of this game are missing: d.bin, e.bin.");
}

#[test]
fn a_whole_game_is_not_said_to_lack_files() {
    let device = Device::new("whole");
    let games = Folder::new("whole-games");
    device.program("bin/duckstation-qt");
    // A .ccd names nothing: its .img it needs, the rest is as it comes; in any letters.
    games.put("psx/Tide.img", b"");
    assert!(device.start(&game(&games, "psx/Tide.ccd", b"")).is_ok());
    games.put("psx/KITE.IMG", b"");
    games.put("psx/KITE.Sub", b"");
    assert!(device.start(&game(&games, "psx/KITE.CCD", b"")).is_ok());
    let shelf = look_at_all(std::slice::from_ref(&games.0));
    assert_eq!(shelf.games.iter().map(|game| game.name.as_str()).collect::<Vec<_>>(), ["KITE", "Tide"]);
    std::fs::remove_file(games.at("psx/Tide.img")).unwrap();
    let tide = game(&games, "psx/Tide.ccd", b"");
    assert_eq!(device.start(&tide).unwrap_err(), Missing::Parts(vec!["Tide.img".into()]));
    // Of a .toc only the lines that name files do.
    let toc = "CD_ROM_XA\nCATALOG \"0000000000000\"\nCD_TEXT {\n LANGUAGE 0 {\n  TITLE \"Orbit\"\n }\n}\nTRACK MODE2_RAW\nDATAFILE \"Orbit.bin\" 04:02:10 // \"first\"\nTRACK AUDIO\nISRC \"AABBB0000001\"\nFILE \"Orbit 2.wav\" 0\n  AUDIOFILE \"Orbit 3.wav\" 0\n";
    let ares = Device::new("whole-toc");
    ares.put_core();
    let orbit = Found { path: games.put("psx/Orbit.toc", toc.as_bytes()), ..tide };
    let named = ["Orbit.bin", "Orbit 2.wav", "Orbit 3.wav"].map(String::from);
    assert_eq!(ares.start(&orbit).unwrap_err(), Missing::Parts(named.to_vec()));
    for name in &named {
        games.put(&format!("psx/{name}"), b"");
    }
    assert_eq!(ares.start(&orbit).unwrap().id, RETROARCH);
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
    let all: Vec<_> = device.here(On::Linux).choices(&kept, &tide).into_iter().map(|one| (one.id, one.now)).collect();
    assert_eq!(all, [(RETROARCH, false), ("mgba", true), ("ares", false)], "each stays in its place");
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
    let bios = device.0.at("home/.config/PCSX2/bios");
    let note = device.start(&tide).unwrap().note;
    assert!(note.contains("has none yet") && note.ends_with(&format!("{}.", bios.display())), "{note}");
    device.0.put("home/.config/PCSX2/bios/mine.bin", b"");
    assert_eq!(device.start(&tide).unwrap().note, "");
    device.0.put("home/.config/PCSX2/inis/PCSX2.ini", b"[Folders]\nBios = /nowhere/else\n");
    assert!(device.start(&tide).unwrap().note.contains("/nowhere/else"));

    // RPCS3 has a folder of its own as soon as it ran; what counts is what is put in it.
    device.program("bin/rpcs3");
    let moss = game(&games, "ps3/Moss.iso", b"");
    device.0.put("home/.config/rpcs3/dev_flash/vsh/etc/made-by-itself", b"");
    let note = device.start(&moss).unwrap().note;
    let folder = device.0.at("home/.config/rpcs3/dev_flash");
    assert!(note.contains("has none yet") && note.ends_with(&format!("{}.", folder.display())), "{note}");
    device.0.put("home/.config/rpcs3/dev_flash/sys/external/mine", b"");
    assert_eq!(device.start(&moss).unwrap().note, "");
    std::fs::create_dir_all(device.0.at("bin/portable")).unwrap();
    assert!(device.start(&moss).unwrap().note.contains("portable"), "all it has is there then");

    device.program("bin/xemu");
    let kite = game(&games, "xbox/Kite.iso", b"");
    assert!(device.start(&kite).unwrap().note.contains("has none yet"));
    let file = device.0.put("home/mine", b"").display().to_string();
    let said = format!("[sys.files]\nbootrom_path = '{file}'\nflashrom_path = \"{file}\"\nhdd_path = '{file}'\n");
    device.0.put("home/.local/share/xemu/xemu/xemu.toml", said.as_bytes());
    assert_eq!(device.start(&kite).unwrap().note, "");

    // On Windows xemu's settings may be beside it, and count before the person's own.
    let note = |on: On, game: &Found| device.here(on).start_on(Some(on), &Kept::default(), game, true).unwrap().note;
    device.0.put("apps/xemu/xemu.exe", b"");
    device.0.put("home/.config/xemu/xemu/xemu.toml", said.as_bytes());
    assert_eq!(note(On::Windows, &kite), "");
    device.0.put("apps/xemu/xemu.toml", b"[sys.files]\nbootrom_path = ''\n");
    assert!(note(On::Windows, &kite).contains("has none yet"));
    device.0.put("apps/xemu/xemu.toml", said.as_bytes());
    device.0.put("home/.config/xemu/xemu/xemu.toml", b"");
    assert_eq!(note(On::Windows, &kite), "");
    device.0.put("apps/RPCS3/rpcs3.exe", b"");
    assert!(note(On::Windows, &moss).contains("has none yet"));
    device.0.put("apps/RPCS3/dev_flash/sys/external/mine", b"");
    assert_eq!(note(On::Windows, &moss), "");
    // Where that cannot be told it is said too, and no more than is known.
    device.0.put("apps/PCSX2/pcsx2-qt.exe", b"");
    let maybe = "If it does not start: PCSX2 asks for files from the console itself, which only you can add.";
    assert_eq!(note(On::Windows, &tide), maybe);
    assert_eq!(note(On::Mac, &tide), maybe, "found on the PATH");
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

    // One that is known and cannot be installed from here is named, and nothing untrue said.
    let words =
        |on: On, game: &Found| device.here(on).start_on(Some(on), &Kept::default(), game, true).unwrap_err().words();
    let moss = game(&games, "ps3/Moss.iso", b"");
    let said = "RPCS3 plays PlayStation 3 games. It is not on this device, and cannot be installed from here.";
    assert_eq!((words(On::Windows, &moss).as_str(), words(On::Mac, &moss).as_str()), (said, said));
    let salt = game(&games, "wiiu/Salt.wua", b"");
    assert!(words(On::Mac, &salt).starts_with("Cemu plays Wii U games."));
    let odd = Found { path: games.put("ps3/Moss.xyz", b""), ..moss };
    assert_eq!(words(On::Windows, &odd), "No program known for PlayStation 3 games opens a file that ends in .xyz.");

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
    assert!(Path::new(start(&kept).unwrap().args.last().unwrap()).ends_with("dos/Ember/TWO.EXE"));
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
    #[cfg(unix)]
    device.0.put("apps/mGBA-0.10.5.appimage", b"");
    assert_eq!(ids(On::Linux), ["pcsx2"], "and mGBA's may not be run");
    // Of several the newest, as its number is read and not as it is spelled.
    let newest = device.program("apps/pcsx2-v2.10.0-linux-appimage-x64-Qt.AppImage");
    assert_eq!(device.here(On::Linux).emulators[0].program, newest);

    device.0.put("apps/PCSX2/pcsx2-qt.exe", b"");
    device.program("bin/xemu.exe");
    assert_eq!(ids(On::Windows), ["pcsx2", "xemu"]);

    device.0.put("apps/CEmu.app/Contents/MacOS/CEmu", b"");
    device.0.put("apps/ares.app/Contents/MacOS/ares", b"");
    assert_eq!(ids(On::Mac), ["ares"], "CEmu is a calculator's");
    let games = Folder::new("places-games");
    let tide = game(&games, "nes/Tide.nes", b"");
    let start = device.here(On::Mac).start_on(Some(On::Mac), &Kept::default(), &tide, false).unwrap();
    let app = device.0.at("apps/ares.app").display().to_string();
    assert_eq!(start.program, Path::new("/usr/bin/open"));
    assert_eq!(start.args[..5], ["-W", "-n", "-a", &app, "--args"]);
    assert_eq!(start.args[5..8], ["--no-file-prompt", "--system", "Famicom"]);
}

#[test]
fn a_program_for_windows_is_not_taken_for_another_of_nearly_its_name() {
    let device = Device::new("windows");
    let ids = || device.here(On::Windows).emulators.iter().map(|one| one.emulator.id).collect::<Vec<_>>();
    // A pocket calculator's, and one to share files with; both also on the PATH.
    for file in ["apps/CEmu/CEmu.exe", "bin/CEmu.exe", "apps/Ares/Ares.exe", "bin/ares.exe"] {
        device.0.put(file, b"");
    }
    assert_eq!(ids(), [""; 0]);
    // What ares cannot be without lies beside it.
    std::fs::create_dir_all(device.0.at("bin/Shaders")).unwrap();
    assert_eq!(ids(), ["ares"]);
    let cemu = Folder(device.0.at("apps/new"));
    cemu.put("Cemu.exe", b"");
    assert_eq!(ids(), ["ares"], "not a folder it is ever in");
}

#[test]
fn what_winget_unpacked_is_found_without_the_path() {
    let device = Device::new("winget");
    let ids = || device.here(On::Windows).emulators.iter().map(|one| one.emulator.id).collect::<Vec<_>>();
    let packages = "apps/Packages";
    let end = "_Microsoft.Winget.Source_8wekyb3d8bbwe";
    device.0.put(&format!("{packages}/CE-Programming.CEmu{end}/CEmu.exe"), b"");
    device.0.put(&format!("{packages}/Cemu.Cemu.Nightly{end}/Cemu.exe"), b"");
    assert_eq!(ids(), [""; 0], "another's packages");
    device.0.put(&format!("{packages}/melonDS.melonDS{end}/melonDS.exe"), b"");
    device.0.put(&format!("{packages}/Cemu.Cemu{end}/Cemu_2.9/Cemu.exe"), b"");
    let newest = device.0.put(&format!("{packages}/Cemu.Cemu{end}/Cemu_2.10/Cemu.exe"), b"");
    device.0.put(&format!("{packages}/ares-emulator.ares{end}/ares-v147/ares.exe"), b"");
    device.0.put(&format!("{packages}/ares-emulator.ares{end}/ares-v147/Shaders/one"), b"");
    assert_eq!(ids(), ["melonds", "cemu", "ares"]);
    let here = device.here(On::Windows);
    assert_eq!(here.emulators.iter().find(|one| one.emulator.id == "cemu").unwrap().program, newest);
    // Packages kept elsewhere have a link here, and what the program needs lies there.
    #[cfg(unix)]
    {
        let real = device.0.put("elsewhere/xemu.exe", b"");
        std::fs::create_dir_all(device.0.at("apps/Links")).unwrap();
        std::os::unix::fs::symlink(&real, device.0.at("apps/Links/xemu.exe")).unwrap();
        let here = device.here(On::Windows);
        assert_eq!(here.emulators.iter().find(|one| one.emulator.id == "xemu").unwrap().program, real);
    }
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
