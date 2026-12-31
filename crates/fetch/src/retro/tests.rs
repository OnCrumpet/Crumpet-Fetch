use super::retroarch::{Places, RetroArch};
use super::*;

/// A folder of its own for a test, gone after it.
pub(super) struct Folder(pub(super) PathBuf);
impl Folder {
    pub(super) fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("crumpet-retro-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        // (A Mac's folder for such things is behind a link.)
        #[cfg(unix)]
        let path = path.canonicalize().unwrap();
        Folder(path)
    }
    pub(super) fn at(&self, file: &str) -> PathBuf {
        file.split('/').fold(self.0.clone(), |path, part| path.join(part))
    }
    pub(super) fn put(&self, file: &str, holds: &[u8]) -> PathBuf {
        // (Part by part, as a folder that is read gives it: Windows writes another line between.)
        let path = self.at(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, holds).unwrap();
        path
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A zip's list of the files in it, with nothing in them.
fn zip(names: &[&str]) -> Vec<u8> {
    let mut list = Vec::new();
    for name in names {
        list.extend(b"PK\x01\x02");
        list.extend([0; 24]);
        list.extend((name.len() as u16).to_le_bytes());
        list.extend([0; 16]);
        list.extend(name.as_bytes());
    }
    let mut whole = b"what was packed".to_vec();
    let start = whole.len() as u32;
    let long = list.len() as u32;
    whole.extend(list);
    whole.extend(b"PK\x05\x06");
    whole.extend([0; 8]);
    whole.extend(long.to_le_bytes());
    whole.extend(start.to_le_bytes());
    whole.extend([0; 2]);
    whole
}

fn listed(shelf: &Shelf) -> Vec<(&str, &str)> {
    shelf.games.iter().map(|game| (game.name.as_str(), game.system.key)).collect()
}

fn game(folder: &Folder) -> Found {
    look(std::slice::from_ref(&folder.0)).games.remove(0)
}

#[test]
fn no_folder_and_no_ending_is_claimed_by_two_systems() {
    let mut endings = HashSet::new();
    let mut folders = HashSet::new();
    let mut keys = HashSet::new();
    for system in SYSTEMS.iter().chain(MORE) {
        assert!(keys.insert(system.key));
        assert!(system.endings.iter().all(|ending| endings.insert(*ending)), "{}", system.name);
        let named: HashSet<String> =
            [system.name, system.database].into_iter().chain(system.folders.iter().copied()).map(plain).collect();
        assert!(named.into_iter().all(|name| folders.insert(name)), "{}", system.name);
    }
    assert!(SYSTEMS.iter().all(|system| !system.cores.is_empty()));
    for system in SYSTEMS.iter().chain(MORE) {
        assert!(system.shared.iter().all(|ending| !system.endings.contains(ending)), "{}", system.name);
    }
}

#[test]
fn a_games_system_is_told_by_its_ending_its_folder_or_what_a_zip_holds() {
    let folder = Folder::new("told");
    let mut header = vec![0; 0x200];
    header[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
    for (file, holds) in [
        ("Tidewater.sfc", b"".to_vec()),
        ("Glasswing.md", header),
        ("README.md", b"# About these games".to_vec()),
        ("notes.txt", Vec::new()),
        ("packed.zip", zip(&["about.txt", "Moss Row.GBA"])),
        ("photos.zip", zip(&["one.jpg"])),
        ("torn.zip", b"PK\x05\x06".to_vec()),
        ("Ember.iso", Vec::new()),
        ("PlayStation/Orbit.chd", Vec::new()),
        ("Nintendo - Super Nintendo Entertainment System/Kite.zip", Vec::new()),
        // The nearest folder says it, and an ending only one system has says more.
        ("snes/extra/Lantern.gb", Vec::new()),
        ("psp/Brass.iso", Vec::new()),
        ("psx/bios/start.bin", Vec::new()),
        (".hidden/Never.nes", Vec::new()),
    ] {
        folder.put(file, &holds);
    }
    let shelf = look(&[folder.0.clone(), folder.0.join("psp"), folder.0.join("away")]);
    assert_eq!(
        listed(&shelf),
        [
            ("Brass", "psp"),
            ("Glasswing", "megadrive"),
            ("Kite", "snes"),
            ("Lantern", "gb"),
            ("Orbit", "psx"),
            ("packed", "gba"),
            ("Tidewater", "snes"),
        ]
    );
    assert_eq!(shelf.unknown, [folder.0.join("Ember.iso")], "nothing says whose disc it is");
    assert_eq!(shelf.missing, [folder.0.join("away")]);
    // A folder that is chosen is asked by its own name, and the one above it.
    folder.put("dreamcast/europe/Dune.chd", b"");
    assert_eq!(listed(&look(&[folder.0.join("dreamcast/europe")])), [("Dune", "dreamcast")]);
}

#[test]
fn a_disc_in_many_files_is_one_game() {
    let folder = Folder::new("discs");
    folder.put(
        "psx/Orbit/Orbit.cue",
        b"FILE \"Orbit (Track 1).bin\" BINARY\n  TRACK 01 MODE2/2352\nFILE Orbit2.bin BINARY\n",
    );
    folder.put("psx/Orbit/Orbit (Track 1).bin", b"");
    folder.put("psx/Orbit/Orbit2.bin", b"");
    folder.put("psx/Alone.bin", b"");
    folder.put("dreamcast/Dune.gdi", b"2\n1 0 4 2352 track01.bin 0\n2 600 0 2352 \"track 02.raw\" 0\n");
    folder.put("dreamcast/track01.bin", b"");
    // Discs a list names, and discs nothing names.
    folder.put("saturn/Moss.m3u", b"# both\nMoss (Disc 1).chd\ndiscs\\Moss (Disc 2).chd\n");
    folder.put("saturn/Moss (Disc 1).chd", b"");
    folder.put("saturn/discs/Moss (Disc 2).chd", b"");
    folder.put("saturn/Ember (Europe) (Disc 2).chd", b"");
    folder.put("saturn/Ember (Europe) (Disc 1).chd", b"");
    // Without a console's folder, the cue is unknown and its track is no second riddle.
    folder.put("other/Kite.cue", b"FILE \"Kite.iso\" BINARY\n");
    folder.put("other/Kite.iso", b"");
    let shelf = look(std::slice::from_ref(&folder.0));
    assert_eq!(
        listed(&shelf),
        [("Alone", "psx"), ("Dune", "dreamcast"), ("Ember", "saturn"), ("Moss", "saturn"), ("Orbit", "psx")]
    );
    assert!(shelf.games[2].path.ends_with("Ember (Europe) (Disc 1).chd"));
    assert_eq!(shelf.unknown, [folder.0.join("other/Kite.cue")]);
}

#[test]
fn a_name_is_said_as_a_person_would() {
    let name = |stem: &str| read_name(stem).0;
    assert_eq!(name("Lantern Keeper, The - Second Light (USA) (Rev 1) [!]"), "The Lantern Keeper - Second Light");
    assert_eq!(name("Orchard, An (Japan)"), "An Orchard");
    assert_eq!(name("moss_and_lantern"), "moss and lantern");
    assert_eq!(name("(prototype)"), "(prototype)");
    assert_eq!(name("Half (open"), "Half (open");
    assert_eq!(read_name("Ember (Disk 2 of 3)").2, Some(2));
    assert_eq!(read_name("Ember (Side B)").2, Some(2));
    assert_eq!(read_name("Ember (Discovery)").2, None);
    assert_eq!(read_name("Ember (Disco)").2, None);
    // Two of one name are each called all their file is; on two consoles, each its name.
    let folder = Folder::new("names");
    for file in ["Tidewater (Europe).nes", "Tidewater (Japan).nes", "Tidewater.gb"] {
        folder.put(file, b"");
    }
    let shelf = look(std::slice::from_ref(&folder.0));
    assert_eq!(listed(&shelf), [("Tidewater", "gb"), ("Tidewater (Europe)", "nes"), ("Tidewater (Japan)", "nes")]);
}

const NOTES: [(&str, &str); 4] = [
    ("snes9x", "display_name = \"Nintendo - SNES / SFC (Snes9x)\"\ncorename = \"Snes9x\"\nsupported_extensions = \"smc|sfc\"\ndatabase = \"Nintendo - Super Nintendo Entertainment System|Nintendo - Satellaview\"\n"),
    ("bsnes", "display_name = \"Nintendo - SNES / SFC (bsnes)\"\ncorename = \"bsnes\"\nsupported_extensions = \"smc|sfc|gb\"\ndatabase = \"Nintendo - Super Nintendo Entertainment System\"\n"),
    ("mednafen_psx", "display_name = \"Sony - PlayStation (Beetle PSX)\"\ncorename = \"Beetle PSX\"\nsupported_extensions = \"cue|chd\"\ndatabase = \"Sony - PlayStation\"\nfirmware_count = 2\nfirmware0_path = \"one.bin\"\nfirmware0_opt = \"false\"\nfirmware1_path = \"two.bin\"\n"),
    ("pcsx_rearmed", "display_name = \"Sony - PlayStation (PCSX ReARMed)\"\ncorename = \"PCSX-ReARMed\"\nsupported_extensions = \"cue|chd\"\ndatabase = \"Sony - PlayStation\"\nfirmware_count = 1\nfirmware0_path = \"one.bin\"\nfirmware0_opt = \"true\"\n"),
];

/// RetroArch as Flathub has it, with these cores.
fn flatpak(folder: &Folder, cores: &[&str]) -> Option<RetroArch> {
    let files = "flatpak/app/org.libretro.RetroArch/current/active/files";
    folder.put(
        &format!("{files}/etc/retroarch.cfg"),
        b"libretro_info_path = \"/app/share/libretro/info\"\n# x = \"y\"\n",
    );
    for (key, note) in NOTES {
        folder.put(&format!("{files}/share/libretro/info/{key}_libretro.info"), note.as_bytes());
    }
    let config = "home/.var/app/org.libretro.RetroArch/config/retroarch";
    folder
        .put(&format!("{config}/retroarch.cfg"), b"libretro_directory = \"~/cores\"\nsystem_directory = \"default\"\n");
    for key in cores {
        folder.put(&format!("home/cores/{key}_libretro.so"), b"");
    }
    find(folder)
}

fn find(folder: &Folder) -> Option<RetroArch> {
    RetroArch::find(&Places {
        home: &folder.0.join("home"),
        config: &folder.0.join("home/.config"),
        flatpak_roots: &[folder.0.join("flatpak")],
        flatpak: Path::new("flatpak"),
        programs: &[folder.0.join("bin")],
        root: &folder.0.join("root"),
    })
}

// (These lay out a Linux device; `On` says which of the others is meant where one is.)
#[cfg(target_os = "linux")]
mod started {
    use super::super::retroarch::On;
    use super::*;

    #[test]
    fn flathubs_retroarch_is_handed_the_core_that_is_here_and_the_game() {
        let games = Folder::new("start-games");
        let path = games.put("snes/Tide water.sfc", b"");
        let folder = Folder::new("start");
        assert_eq!(find(&folder), None);
        // Both play it: the one preferred.
        let program = flatpak(&folder, &["bsnes", "snes9x"]).unwrap();
        let start = program.start(&game(&games), true).unwrap();
        let core = folder.0.join("home/cores/snes9x_libretro.so");
        assert_eq!(start.program, Path::new("flatpak"));
        assert_eq!(
            start.args,
            ["run", "org.libretro.RetroArch", "--fullscreen", "-L", core.to_str().unwrap(), path.to_str().unwrap()]
        );
        assert!(start.needs.is_empty());
        // One that is not preferred is better than none; a zip is unpacked for any.
        std::fs::remove_file(core).unwrap();
        std::fs::remove_file(&path).unwrap();
        games.put("snes/Tidewater.zip", b"");
        let start = find(&folder).unwrap().start(&game(&games), false).unwrap();
        assert!(start.args[3].ends_with("bsnes_libretro.so") && start.args[2] == "-L");
    }

    #[test]
    fn a_core_that_is_not_here_is_named_as_retroarch_lists_it() {
        let games = Folder::new("none-games");
        games.put("Tidewater.sfc", b"");
        let folder = Folder::new("none");
        let why = flatpak(&folder, &["mednafen_psx"]).unwrap().start(&game(&games), false).unwrap_err();
        assert_eq!(
            (why.system.key, why.get.as_str()),
            ("snes", "Nintendo - SNES / SFC (bsnes)"),
            "not Snes9x, whose licence is not free"
        );
        assert!(why.in_retroarch && why.core == "bsnes");
        let fetch = why.fetch.unwrap();
        assert!(
            fetch.from.starts_with("https://buildbot.libretro.com/nightly/linux/") && fetch.from.ends_with("/latest/")
        );
        assert_eq!(fetch.file, "bsnes_libretro.so");
        assert!(fetch.into.ends_with("home/cores"), "where its settings say: {fetch:?}");
    }

    fn found_on(on: On, folder: &Folder) -> Option<RetroArch> {
        let [home, config, root] = ["home", "roaming", "root"].map(|name| folder.0.join(name));
        let programs = [folder.0.join("bin")];
        let flatpak = Path::new("flatpak");
        let places =
            Places { home: &home, config: &config, flatpak_roots: &[], flatpak, programs: &programs, root: &root };
        RetroArch::find_on(on, &places)
    }

    #[test]
    fn a_core_is_not_fetched_for_a_retroarch_that_could_not_load_it() {
        let games = Folder::new("bits-games");
        games.put("Tidewater.sfc", b"");
        let fetches = |bits: &[u8], cores: &str| {
            let folder = Folder::new("bits");
            let mut program = vec![0; 0x40];
            program[0x3c] = 0x40;
            program.extend([b"PE\0\0", bits].concat());
            folder.put("root/RetroArch/retroarch.exe", &program);
            folder.put("root/RetroArch/retroarch.cfg", format!("libretro_directory = \"{cores}\"\n").as_bytes());
            let found = found_on(On::Windows, &folder).unwrap();
            found.start(&game(&games), false).unwrap_err().fetch.is_some()
        };
        assert!(fetches(b"\x64\x86", ":\\cores") && !fetches(b"\x4c\x01", ":\\cores"));
        assert!(!fetches(b"\x64\x86", "cores"), "nor into a folder that nobody can tell");
    }

    #[test]
    fn the_cores_that_could_be_fetched_again_are_those_that_play_something_here() {
        let games = Folder::new("again-games");
        for name in ["snes/Tidewater.sfc", "snes/Fern.sfc", "genesis/Moss.gen"] {
            games.put(name, b"");
        }
        let shelf = super::look_at_all(std::slice::from_ref(&games.0));
        assert_eq!(shelf.games.len(), 3);
        // (The one for the PlayStation has nothing to play. Genesis Plus GX is the person's own
        // choice: it is not under a free licence.)
        let folder = Folder::new("again");
        let found = flatpak(&folder, &["bsnes", "genesis_plus_gx", "mednafen_psx"]).unwrap();
        let here = found.cores_of(&shelf.games);
        let said: Vec<_> = here.iter().map(|one| (one.core.file.as_str(), one.systems.as_slice())).collect();
        assert_eq!(said, [("bsnes_libretro.so", &["Super Nintendo"][..])]);
        let core = &here[0].core;
        assert!(core.path().is_file() && core.from.ends_with("/latest/") && !core.is_locked());
        folder.put("home/cores/bsnes_libretro.lck", b"");
        assert!(core.is_locked());
        // Where RetroArch itself would fetch none, or they are the system's packages.
        folder.put("bin/retroarch", b"");
        folder.put("root/usr/lib/libretro/bsnes_libretro.so", b"");
        std::fs::remove_dir_all(folder.0.join("flatpak")).unwrap();
        assert!(find(&folder).unwrap().cores_of(&shelf.games).is_empty());
        folder.put("home/.config/retroarch/cores/bsnes_libretro.so", b"");
        assert_eq!(find(&folder).unwrap().cores_of(&shelf.games).len(), 1);
        folder.put("root/etc/retroarch.cfg", b"menu_show_core_updater = \"false\"\n");
        assert!(find(&folder).unwrap().cores_of(&shelf.games).is_empty());
    }

    #[test]
    fn a_core_that_may_not_be_used_to_earn_is_never_fetched_for_somebody() {
        let games = Folder::new("free-games");
        games.put("megacd/Harbor.chd", b"");
        let folder = Folder::new("free");
        let why = flatpak(&folder, &["mednafen_psx"]).unwrap().start(&game(&games), false).unwrap_err();
        assert_eq!((why.core, why.fetch), ("genesis_plus_gx", None));
    }

    #[test]
    fn a_core_that_lacks_the_consoles_own_files_comes_after_one_that_does_without() {
        let games = Folder::new("needs-games");
        games.put("psx/Orbit.chd", b"");
        let orbit = game(&games);
        let folder = Folder::new("needs");
        let alone = flatpak(&folder, &["mednafen_psx"]).unwrap().start(&orbit, false).unwrap();
        assert_eq!(alone.needs, ["one.bin", "two.bin"]);
        assert!(alone.folder.ends_with("config/retroarch/system"));
        let both = flatpak(&folder, &["mednafen_psx", "pcsx_rearmed"]).unwrap().start(&orbit, false).unwrap();
        assert!(both.args.iter().any(|arg| arg.ends_with("pcsx_rearmed_libretro.so")) && both.needs.is_empty());
        // One region's file is enough.
        folder.put("home/.var/app/org.libretro.RetroArch/config/retroarch/system/two.bin", b"");
        assert!(flatpak(&folder, &["mednafen_psx"]).unwrap().start(&orbit, false).unwrap().needs.is_empty());
    }

    #[test]
    fn the_systems_own_retroarch_has_its_cores_where_packages_put_them() {
        let games = Folder::new("system-games");
        games.put("Tidewater.sfc", b"");
        let folder = Folder::new("system");
        let program = folder.put("bin/retroarch", b"");
        folder.put("root/etc/retroarch.cfg", b"menu_show_core_updater = \"false\"\n");
        let why = find(&folder).unwrap().start(&game(&games), false).unwrap_err();
        assert!(!why.in_retroarch && why.fetch.is_none(), "its cores are the system's packages");
        assert_eq!(why.get, "bsnes", "nothing here says what it is listed as");
        // (Without a note of what it plays, a core is known by its name.)
        folder.put("root/usr/lib/libretro/snes9x_libretro.so", b"");
        let start = find(&folder).unwrap().start(&game(&games), false).unwrap();
        assert_eq!((start.program, start.args[0].as_str()), (program, "-L"));
    }

    #[test]
    fn retroarch_on_windows_and_on_a_mac_keeps_its_things_elsewhere() {
        let games = Folder::new("others-games");
        games.put("snes/Tide water.sfc", b"");
        games.put("psx/Orbit.chd", b"");
        let shelf = look(std::slice::from_ref(&games.0));
        let (orbit, tide) = (&shelf.games[0], &shelf.games[1]);
        let folder = Folder::new("others");
        let find = |on: On| found_on(on, &folder);
        let note = |name: &str| {
            format!("database = \"Sony - PlayStation\"\nsupported_extensions = \"chd\"\ncorename = \"{name}\"\nfirmware_count = 1\nfirmware0_path = \"one.bin\"\n")
        };
        assert_eq!((find(On::Windows), find(On::Mac)), (None, None));

        let base = "root/RetroArch-Win64";
        let program = folder.put(&format!("{base}/retroarch.exe"), b"");
        folder.put(
            &format!("{base}/retroarch.cfg"),
            b"system_directory = \":\\system\\files\"\nlibretro_directory = \":\\cores\"\n",
        );
        let core = folder.put(&format!("{base}/cores/bsnes_libretro.dll"), b"");
        folder.put(&format!("{base}/cores/pcsx_rearmed_libretro.dll"), b"");
        folder.put(&format!("{base}/info/pcsx_rearmed_libretro.info"), note("PCSX-ReARMed").as_bytes());
        folder.put(&format!("{base}/playlists/logs/PCSX-ReARMed/Orbit.lrtl"), b"{\"runtime\": \"0:01:00\"}");
        let found = find(On::Windows).unwrap();
        let start = found.start(tide, true).unwrap();
        assert_eq!(start.program, program);
        assert_eq!(start.args[..2], ["--fullscreen", "-L"]);
        assert_eq!(PathBuf::from(&start.args[2]), core);
        let start = found.start(orbit, true).unwrap();
        assert_eq!(
            (start.needs, start.folder),
            (vec!["one.bin".to_string()], folder.0.join(base).join("system/files"))
        );
        assert_eq!(found.played(orbit).0, 60);

        let program = folder.put("home/Applications/RetroArch.app/Contents/MacOS/RetroArch", b"");
        let base = "home/Library/Application Support/RetroArch";
        folder.put(&format!("{base}/config/retroarch.cfg"), b"libretro_directory = \"default\"\n");
        folder.put(&format!("{base}/cores/pcsx_rearmed_libretro.dylib"), b"");
        folder.put(&format!("{base}/info/pcsx_rearmed_libretro.info"), note("PCSX-ReARMed").as_bytes());
        folder.put("home/Documents/RetroArch/playlists/logs/PCSX-ReARMed/Orbit.lrtl", b"{\"runtime\": \"0:02:00\"}");
        let found = find(On::Mac).unwrap();
        let start = found.start(orbit, false).unwrap();
        assert_eq!((start.program, start.folder), (program, folder.0.join("home/Documents/RetroArch/system")));
        assert_eq!(found.played(orbit).0, 120);
        assert_eq!(found.start(tide, false).unwrap_err().get, "bsnes");
    }

    #[test]
    fn what_retroarch_wrote_of_a_game_and_its_picture_are_shown() {
        let games = Folder::new("told-games");
        games.put("snes/Tide & Water (Europe).sfc", b"");
        let folder = Folder::new("wrote");
        flatpak(&folder, &["snes9x", "bsnes"]).unwrap();
        let base = "home/.var/app/org.libretro.RetroArch/config/retroarch";
        for (core, time) in [("Snes9x", "41:05:09"), ("bsnes", "0:00:51"), ("Beetle PSX", "9:00:00")] {
            let said = format!("{{\n  \"version\": \"1.0\",\n  \"runtime\": \"{time}\",\n  \"last_played\": \"2026-12-22 21:10:09\"\n}}\n");
            folder.put(&format!("{base}/playlists/logs/{core}/Tide & Water (Europe).lrtl"), said.as_bytes());
        }
        let boxes = "thumbnails/Nintendo - Super Nintendo Entertainment System/Named_Boxarts";
        let picture = folder.put(&format!("{base}/{boxes}/Tide _ Water (Europe).png"), b"");
        let shelf = look(std::slice::from_ref(&games.0));
        let program = find(&folder);
        let copy = copies(&shelf, program.as_ref()).remove(0);
        assert_eq!((copy.name.as_str(), copy.system, copy.installed), ("Tide & Water", "Super Nintendo", true));
        assert_eq!(copy.played, 41 * 3600 + 5 * 60 + 9 + 51);
        assert!(crate::library::now_unix().abs_diff(copy.last) < 60);
        assert_eq!(copy.icon, picture.display().to_string());
        assert_eq!(crate::model::AppId::parse(&copy.id.to_string()), Some(copy.id.clone()));
        // Without RetroArch it is listed all the same.
        assert_eq!(copies(&shelf, None)[0].played, 0);
    }
}

#[test]
fn a_folder_is_chosen_from_those_that_are_shown() {
    let folder = Folder::new("choose");
    for file in ["beta/x", "Alpha/x", ".config/x", "file"] {
        folder.put(file, b"");
    }
    assert_eq!(folders_in(&folder.0), [folder.0.join("Alpha"), folder.0.join("beta")]);
    assert!(folders_in(&folder.0.join("gone")).is_empty());
    assert_eq!(places(&folder.0)[0], folder.0);
}

#[test]
fn further_systems_are_found_where_they_are_asked_for() {
    let folder = Folder::new("all");
    let sfo = folders::tests::sfo(&[("TITLE", "Glasswing: The Long Way")]);
    for (file, holds) in [
        ("ps3/BLUS00000/PS3_GAME/USRDIR/EBOOT.BIN", b"".as_slice()),
        ("ps3/BLUS00000/PS3_GAME/PARAM.SFO", &sfo),
        ("ps3/Kite Season/USRDIR/EBOOT.BIN", b""),
        // Told by what is in it, wherever it lies.
        ("other/tide/code/tide.rpx", b""),
        ("other/tide/meta/meta.xml", b"<longname_en type=\"string\">Tidewater</longname_en>"),
        ("dos/Lantern Keeper (1993)/LANTERNK.EXE", b""),
        ("dos/Lantern Keeper (1993)/DATA/MORE.EXE", b""),
        ("dos/Puzzles/Orbit/ORBIT.COM", b""),
        ("scummvm/Moss Row/MOSS.000", b""),
        ("scummvm/Salt/salt.scummvm", b"salt"),
        ("arcade/harbour.zip", b""),
        ("arcade/harbour/harbour.chd", b""),
        ("arcade/neogeo.zip", b""),
        ("arcade/pacman.zip", b""),
        ("ps2/Ember.cue", b"FILE \"Ember.bin\" BINARY"),
        ("ps2/Ember.bin", b""),
        ("ps2/Drift.iso.gz", b""),
        ("snes/Marble.sfc", b""),
    ] {
        folder.put(file, holds);
    }
    let shelf = look_at_all(std::slice::from_ref(&folder.0));
    let expected = [
        ("Drift", "ps2"),
        ("Ember", "ps2"),
        ("Glasswing: The Long Way", "ps3"),
        ("harbour", "arcade"),
        ("Kite Season", "ps3"),
        ("Lantern Keeper", "dos"),
        ("Marble", "snes"),
        ("Moss Row", "scummvm"),
        ("Orbit", "dos"),
        ("Pac-Man", "arcade"),
        ("Salt", "scummvm"),
        ("Tidewater", "wiiu"),
    ];
    assert_eq!(listed(&shelf), expected);
    assert!(shelf.unknown.is_empty(), "{:?}", shelf.unknown);
    let of = |name: &str| shelf.games.iter().find(|game| game.name == name).unwrap().path.clone();
    assert_eq!(of("Tidewater"), folder.0.join("other/tide"));
    assert_eq!(of("Salt"), folder.0.join("scummvm/Salt/salt.scummvm"));
    // One game's own folder may be the one that is chosen, and chosen twice over.
    let twice = look_at_all(&[folder.0.join("other/tide"), folder.0.join("other")]);
    assert_eq!(listed(&twice), [("Tidewater", "wiiu")]);
    // Whoever asks as before is answered as before.
    let before = look(std::slice::from_ref(&folder.0));
    assert_eq!(listed(&before), [("Marble", "snes")]);
    assert_eq!(before.unknown.len(), 2, "a .cue and a .chd of no system it knows");
}

/// The beginning of a program for MS-DOS, or of one that is more than that.
fn exe(kind: &[u8; 2]) -> Vec<u8> {
    let mut file = b"MZ".to_vec();
    file.resize(0x3c, 0);
    file.extend(0x80_u32.to_le_bytes());
    file.resize(0x80, 0);
    file.extend(kind);
    file
}

#[test]
fn a_game_for_windows_is_none_for_ms_dos() {
    let folder = Folder::new("pc");
    for (file, holds) in [
        ("pc/Harbour/Harbour.exe", exe(b"PE")),
        ("pc/Harbour/play.bat", b"start Harbour.exe".to_vec()),
        ("pc/Marble/MARBLE.EXE", exe(b"NE")),
        ("pc/Loose.exe", exe(b"PE")),
        ("pc/Drift/DRIFT.EXE", exe(b"LE")),
        ("pc/Moss/MOSS.EXE", b"MZ".to_vec()),
        ("pc/Moss/Launcher.exe", exe(b"PE")),
        ("pc/Row/ROW.BAT", b"".to_vec()),
        ("pc/TIDE.EXE", exe(&[0, 0])),
    ] {
        folder.put(file, &holds);
    }
    let shelf = look_at_all(std::slice::from_ref(&folder.0));
    assert_eq!(listed(&shelf), [("Drift", "dos"), ("Moss", "dos"), ("Row", "dos"), ("TIDE", "dos")]);
    let programs = folders::programs(&folder.at("pc/Moss"));
    assert_eq!(programs, [folder.at("pc/Moss/MOSS.EXE")]);
}

#[test]
fn one_games_own_folder_may_be_chosen() {
    let folder = Folder::new("one");
    folder.put("dos/Ember/EMBER.EXE", b"");
    folder.put("dos/Ember/SETUP.EXE", b"");
    folder.put("dos/More/Kite/KITE.EXE", b"");
    let ember = look_at_all(&[folder.at("dos/Ember")]);
    assert_eq!(listed(&ember), [("Ember", "dos")]);
    assert_eq!(ember.games[0].path, folder.at("dos/Ember"));
    assert_eq!(listed(&look_at_all(&[folder.at("dos/More")])), [("Kite", "dos")]);
    assert_eq!(listed(&look_at_all(&[folder.at("dos/Ember"), folder.at("dos")])).len(), 2);
    // (A folder of its own that is no game does not make it less one.)
    folder.put("dos/Ember/DATA/EMBER.DAT", b"");
    assert_eq!(listed(&look_at_all(&[folder.at("dos/Ember")])), [("Ember", "dos")]);
}

#[test]
fn a_chosen_folder_of_several_games_is_not_taken_for_one() {
    let folder = Folder::new("several");
    folder.put("scummvm/English/Moss Row/MOSS.000", b"");
    folder.put("scummvm/English/Salt/salt.scummvm", b"salt");
    folder.put("scummvm/English/desktop.ini", b"");
    let english = look_at_all(&[folder.at("scummvm/English")]);
    assert_eq!(listed(&english), [("Moss Row", "scummvm"), ("Salt", "scummvm")]);
    // A menu beside the games that starts them.
    folder.put("pc/Old/MENU.BAT", b"");
    folder.put("pc/Old/Ember/EMBER.EXE", b"");
    folder.put("pc/Old/Kite/KITE.EXE", b"");
    let old = look_at_all(&[folder.at("pc/Old")]);
    let games: Vec<&str> = listed(&old).into_iter().map(|(name, _)| name).collect();
    assert!(games.contains(&"Ember") && games.contains(&"Kite") && !games.contains(&"Old"), "{games:?}");
}

#[test]
fn a_folder_of_several_games_in_a_chosen_one_is_not_taken_for_one() {
    let folder = Folder::new("several-inner");
    for (file, holds) in [
        ("scummvm/English/Moss Row/MOSS.000", b"".as_slice()),
        ("scummvm/English/Salt/SALT.DAT", b""),
        ("scummvm/English/desktop.ini", b""),
        ("scummvm/Other/Orbit/orbit.scummvm", b"orbit"),
        ("scummvm/Other/LIST.000", b""),
        // One game, whose files are in folders beside its own.
        ("scummvm/Tidewater/TIDE.000", b""),
        ("scummvm/Tidewater/VIDEO/ONE.SMK", b""),
        ("scummvm/Tidewater/SOUND/ONE.WAV", b""),
        ("pc/Old/MENU.BAT", b""),
        ("pc/Old/Ember/EMBER.EXE", b""),
        ("pc/Two/GO.BAT", b""),
        ("pc/Two/Kite/PLAY.EXE", b""),
        ("pc/Two/Drift/PLAY.EXE", b""),
        // And one here, by its name, or because its folder's program is not called as that is.
        ("pc/Lantern/LANTERN.EXE", b""),
        ("pc/Lantern/EDITOR/EDITOR.EXE", b""),
        ("pc/Lantern Keep/LK.EXE", b""),
        ("pc/Lantern Keep/EDITOR/EDITOR.EXE", b""),
        ("pc/Marble/GO.EXE", b""),
        ("pc/Marble/DATA/MORE.EXE", b""),
        ("pc/Marble/SETUP/SETUP.EXE", b""),
    ] {
        folder.put(file, holds);
    }
    let names =
        |of: &str| -> Vec<String> { look_at_all(&[folder.at(of)]).games.into_iter().map(|game| game.name).collect() };
    assert_eq!(names("scummvm"), ["Moss Row", "Orbit", "Salt", "Tidewater"]);
    // (The menu too, which is a program as good as another.)
    assert_eq!(names("pc"), ["Drift", "Ember", "GO", "Kite", "Lantern", "Lantern Keep", "Marble", "MENU"]);
    // From above, all the same.
    assert_eq!(names("").len(), 12);
}

#[test]
fn what_starts_a_game_for_ms_dos_is_told_by_its_name_or_asked() {
    let folder = Folder::new("dos");
    for file in [
        "Lantern Keeper/LANTERNK.EXE",
        "Lantern Keeper/EDITOR.EXE",
        "Kite/KITE.EXE",
        "Kite/KITE.BAT",
        "Orbit/SETUP.EXE",
        "Orbit/GO.EXE",
        "Ember/ONE.EXE",
        "Ember/TWO.EXE",
        "Salt/INSTALL.EXE",
    ] {
        folder.put(file, b"");
    }
    let starts = |name: &str| {
        folders::starts_dos(&folder.0.join(name)).map(|file| file.file_name().unwrap().to_string_lossy().to_string())
    };
    assert_eq!(starts("Lantern Keeper").as_deref(), Some("LANTERNK.EXE"));
    assert_eq!(starts("Kite").as_deref(), Some("KITE.BAT"));
    assert_eq!(starts("Orbit").as_deref(), Some("GO.EXE"));
    assert_eq!((starts("Ember"), starts("Salt")), (None, None));
}
