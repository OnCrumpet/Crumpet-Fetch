//! Programs, besides RetroArch, that each play the games of one console or of a few:
//! which there are, where they are on this device, and how each is handed a game.
//!
//! What is here is only looked for, and only facts are kept: what a program is called,
//! where its installer puts it, which files it opens, and the words it takes as it is
//! started. Those were read in each program's own source or manual on 2026-12-29
//! (Playnite's list of emulators, MIT, was the start). A game is always handed over as one
//! argument by itself, with the whole of its path: never in a line for a shell, and never
//! so that a name could be taken for an option.
//!
//! There is none for the Switch. DuckStation is started where it is, and never offered:
//! its licence keeps others from handing it on.
//!
//! [Tried on Linux under a virtual screen, started as `starts` says, with small games made
//! for it. Shown on the whole screen: RetroArch 1.18 (Nestopia, mGBA), mGBA 0.10.5, melonDS
//! 1.0, DOSBox Staging 0.82.2, ScummVM 2.8 (a game its makers gave away) and ares 134, whose
//! first start was in a window. PPSSPP 1.19.3 opened the game, which draws nothing. MAME
//! 0.264, Flycast 2.5 and Azahar 2122.1 read the file they were handed and refused it, as it
//! was no whole game; Flycast's was not seen to fill the screen, nor Azahar's. PCSX2 2.4,
//! xemu 0.8.96 and Cemu 2.6 took their words and showed the questions of a first start, which
//! come before the game. Mesen 2.1.1 crashed there whatever it was told. RPCS3 and DuckStation
//! were not run, nor anything on Windows or on a Mac.]
//! [From Flathub, on an Arch desktop: Dolphin 2612 ran a GameCube disc, with its question of a
//! first start before it, and DOSBox Staging 0.83.1 the program chosen of two. mGBA 0.11.0
//! opened its game, and nothing was drawn there, started by hand either.]

use super::retroarch::On;
use super::{ending, folders, parts, retroarch, Found, LISTS};
use crate::model::{AppId, SourceKind};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// What a program from Flathub may read of the person's files by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sees {
    /// Everything, or everything but for writing.
    All,
    /// The home folder; a game elsewhere has to be shown to it.
    Home,
    Nothing,
}

/// A program that plays games of one or a few of the systems.
#[derive(Debug, PartialEq, Eq)]
pub struct Emulator {
    /// What a choice of the person's is kept under.
    pub id: &'static str,
    pub name: &'static str,
    /// Where it can be had: at Flathub, at winget, as a Homebrew cask. "" where it is not
    /// there, or may not be offered.
    flathub: &'static str,
    winget: &'static str,
    cask: &'static str,
    /// Its id at Flathub also where it is not to be offered.
    flatpak: &'static str,
    sees: Sees,
    /// What the program is called on Linux.
    linux: &'static [&'static str],
    /// How its AppImage's name begins, in small letters.
    appimage: &'static [&'static str],
    /// Its program for Windows, in the folder its installer or its zip makes.
    windows: &'static [&'static str],
    /// On a Mac, in the Applications folder.
    mac: &'static str,
    /// The systems whose games it plays, each with the word it knows it by, where it
    /// wants one.
    plays: &'static [(&'static str, &'static str)],
    /// Those of them it cannot play without files from the console itself.
    asks: &'static [&'static str],
    /// The files it opens.
    takes: &'static [&'static str],
    /// What comes before the game's file: always, and for the whole screen; and right
    /// before the file.
    always: &'static [&'static str],
    whole_screen: &'static [&'static str],
    before: &'static [&'static str],
}

/// Those that are known, the one to prefer first.
pub const EMULATORS: [Emulator; 16] = [
    Emulator {
        id: "dolphin",
        name: "Dolphin",
        flathub: "org.DolphinEmu.dolphin-emu",
        // (winget's is of 2016.)
        winget: "",
        cask: "dolphin",
        flatpak: "org.DolphinEmu.dolphin-emu",
        sees: Sees::Nothing,
        // (`dolphin` by itself is KDE's file manager.)
        linux: &["dolphin-emu"],
        appimage: &["dolphin-emu", "dolphin_emulator"],
        windows: &["Dolphin-x64/Dolphin.exe", "Dolphin/Dolphin.exe"],
        mac: "Dolphin.app",
        plays: &[("gc", ""), ("wii", "")],
        asks: &[],
        takes: &["gcm", "iso", "tgc", "wbfs", "ciso", "gcz", "wia", "rvz", "m3u", "dol", "elf", "wad"],
        always: &["--batch"],
        whole_screen: &["--config", "Dolphin.Display.Fullscreen=True"],
        before: &["--exec"],
    },
    Emulator {
        id: "pcsx2",
        name: "PCSX2",
        flathub: "net.pcsx2.PCSX2",
        winget: "PCSX2Team.PCSX2",
        cask: "pcsx2",
        flatpak: "net.pcsx2.PCSX2",
        sees: Sees::All,
        linux: &["pcsx2-qt"],
        appimage: &["pcsx2"],
        windows: &["PCSX2/pcsx2-qt.exe"],
        mac: "PCSX2.app",
        plays: &[("ps2", "")],
        asks: &["ps2"],
        takes: &["iso", "bin", "img", "mdf", "gz", "cso", "zso", "chd"],
        always: &["-batch"],
        whole_screen: &["-fullscreen"],
        before: &["--"],
    },
    Emulator {
        id: "rpcs3",
        name: "RPCS3",
        flathub: "net.rpcs3.RPCS3",
        winget: "",
        cask: "",
        flatpak: "net.rpcs3.RPCS3",
        sees: Sees::Home,
        linux: &["rpcs3"],
        appimage: &["rpcs3"],
        windows: &["RPCS3/rpcs3.exe"],
        mac: "RPCS3.app",
        plays: &[("ps3", "")],
        asks: &["ps3"],
        takes: &["iso"],
        always: &["--no-gui"],
        whole_screen: &["--fullscreen"],
        before: &[],
    },
    Emulator {
        id: "ppsspp",
        name: "PPSSPP",
        flathub: "org.ppsspp.PPSSPP",
        winget: "PPSSPPTeam.PPSSPP",
        cask: "ppsspp-emulator",
        flatpak: "org.ppsspp.PPSSPP",
        sees: Sees::All,
        linux: &["PPSSPPSDL", "PPSSPPQt", "ppsspp-sdl", "ppsspp-qt", "ppsspp"],
        appimage: &["ppsspp"],
        windows: &["PPSSPP/PPSSPPWindows64.exe", "PPSSPP/PPSSPPWindowsARM64.exe"],
        mac: "PPSSPPSDL.app",
        plays: &[("psp", "")],
        asks: &[],
        takes: &["iso", "cso", "pbp", "chd"],
        always: &[],
        whole_screen: &["--fullscreen"],
        before: &[],
    },
    Emulator {
        id: "melonds",
        name: "melonDS",
        flathub: "net.kuribo64.melonDS",
        winget: "melonDS.melonDS",
        // (Homebrew has switched its cask off.)
        cask: "",
        flatpak: "net.kuribo64.melonDS",
        sees: Sees::Home,
        linux: &["melonDS"],
        appimage: &["melonds"],
        windows: &["melonDS/melonDS.exe"],
        mac: "melonDS.app",
        plays: &[("nds", "")],
        asks: &[],
        takes: &["nds", "zip", "7z"],
        always: &[],
        whole_screen: &["--fullscreen"],
        before: &[],
    },
    Emulator {
        id: "azahar",
        name: "Azahar",
        flathub: "org.azahar_emu.Azahar",
        winget: "AzaharEmu.Azahar",
        cask: "",
        flatpak: "org.azahar_emu.Azahar",
        sees: Sees::All,
        linux: &["azahar"],
        appimage: &["azahar"],
        windows: &["Azahar/azahar.exe"],
        mac: "Azahar.app",
        plays: &[("3ds", "")],
        asks: &[],
        takes: &["3ds", "3dsx", "cci", "cxi", "zcci", "zcxi", "z3dsx"],
        always: &[],
        whole_screen: &["-f"],
        before: &[],
    },
    Emulator {
        id: "cemu",
        name: "Cemu",
        flathub: "info.cemu.Cemu",
        winget: "Cemu.Cemu",
        // (Homebrew's `cemu` is another program: a pocket calculator's.)
        cask: "",
        flatpak: "info.cemu.Cemu",
        sees: Sees::All,
        linux: &["cemu", "Cemu"],
        appimage: &["cemu"],
        windows: &["Cemu/Cemu.exe"],
        mac: "Cemu.app",
        plays: &[("wiiu", "")],
        asks: &[],
        takes: &["wua", "wud", "wux", "rpx"],
        always: &[],
        whole_screen: &["-f"],
        before: &["-g"],
    },
    Emulator {
        id: "xemu",
        name: "xemu",
        flathub: "app.xemu.xemu",
        winget: "xemu-project.xemu",
        cask: "xemu",
        flatpak: "app.xemu.xemu",
        sees: Sees::All,
        linux: &["xemu"],
        appimage: &["xemu"],
        windows: &["xemu/xemu.exe"],
        mac: "xemu.app",
        plays: &[("xbox", "")],
        asks: &["xbox"],
        takes: &["iso", "xiso"],
        always: &[],
        whole_screen: &["-full-screen"],
        before: &["-dvd_path"],
    },
    Emulator {
        id: "flycast",
        name: "Flycast",
        flathub: "org.flycast.Flycast",
        winget: "",
        cask: "",
        flatpak: "org.flycast.Flycast",
        sees: Sees::All,
        linux: &["flycast"],
        appimage: &["flycast"],
        windows: &["Flycast/flycast.exe"],
        mac: "Flycast.app",
        plays: &[("dreamcast", "")],
        asks: &[],
        takes: &["gdi", "cdi", "chd", "cue"],
        always: &[],
        whole_screen: &["-config", "window:fullscreen=yes"],
        before: &[],
    },
    Emulator {
        id: "scummvm",
        name: "ScummVM",
        flathub: "org.scummvm.ScummVM",
        winget: "ScummVM.ScummVM",
        cask: "scummvm-app",
        flatpak: "org.scummvm.ScummVM",
        sees: Sees::Home,
        linux: &["scummvm"],
        appimage: &["scummvm"],
        windows: &["ScummVM/scummvm.exe"],
        mac: "ScummVM.app",
        plays: &[("scummvm", "")],
        asks: &[],
        takes: &["scummvm", "svm"],
        always: &[],
        whole_screen: &["--fullscreen"],
        before: &[],
    },
    Emulator {
        id: "dosbox",
        // (DOSBox itself and DOSBox-X go by `dosbox` too, and take the same words.)
        name: "DOSBox Staging",
        flathub: "io.github.dosbox-staging",
        winget: "DOSBoxStaging.DOSBoxStaging",
        cask: "dosbox-staging-app",
        flatpak: "io.github.dosbox-staging",
        sees: Sees::Home,
        linux: &["dosbox-staging", "dosbox"],
        appimage: &["dosbox-staging"],
        windows: &["DOSBox Staging/dosbox.exe"],
        mac: "DOSBox Staging.app",
        plays: &[("dos", "")],
        asks: &[],
        takes: &["exe", "com", "bat"],
        always: &["-exit"],
        whole_screen: &["-fullscreen"],
        before: &[],
    },
    Emulator {
        id: "mame",
        name: "MAME",
        flathub: "org.mamedev.MAME",
        winget: "",
        cask: "",
        flatpak: "org.mamedev.MAME",
        sees: Sees::All,
        linux: &["mame"],
        appimage: &["mame"],
        windows: &["MAME/mame.exe", "mame/mame.exe"],
        mac: "",
        plays: &[("arcade", "")],
        asks: &[],
        takes: &["zip", "7z"],
        always: &["-skip_gameinfo"],
        // (It takes the whole screen where it is not told `-window`.)
        whole_screen: &[],
        before: &[],
    },
    Emulator {
        id: "duckstation",
        name: "DuckStation",
        flathub: "",
        winget: "",
        cask: "",
        flatpak: "org.duckstation.DuckStation",
        sees: Sees::Nothing,
        linux: &["duckstation-qt"],
        appimage: &["duckstation"],
        windows: &[
            "DuckStation/duckstation-qt-x64-ReleaseLTCG.exe",
            "DuckStation/duckstation-qt-ARM64-ReleaseLTCG.exe",
        ],
        mac: "DuckStation.app",
        plays: &[("psx", "")],
        asks: &["psx"],
        takes: &["cue", "bin", "img", "iso", "chd", "pbp", "m3u", "mds", "ccd"],
        always: &["-batch"],
        whole_screen: &["-fullscreen"],
        before: &["--"],
    },
    Emulator {
        id: "mgba",
        name: "mGBA",
        flathub: "io.mgba.mGBA",
        winget: "JeffreyPfau.mGBA",
        cask: "mgba-app",
        flatpak: "io.mgba.mGBA",
        sees: Sees::All,
        linux: &["mgba-qt", "mgba"],
        appimage: &["mgba"],
        windows: &["mGBA/mGBA.exe"],
        mac: "mGBA.app",
        plays: &[("gba", ""), ("gb", ""), ("gbc", "")],
        asks: &[],
        takes: &["gba", "gb", "gbc", "bin", "zip", "7z"],
        always: &[],
        whole_screen: &["-f"],
        before: &[],
    },
    Emulator {
        id: "ares",
        name: "ares",
        flathub: "dev.ares.ares",
        winget: "ares-emulator.ares",
        cask: "ares-emulator",
        flatpak: "dev.ares.ares",
        sees: Sees::All,
        linux: &["ares"],
        appimage: &["ares"],
        windows: &["ares/ares.exe"],
        mac: "ares.app",
        // Its own names for them (`desktop-ui/emulator`).
        plays: &[
            ("nes", "Famicom"),
            ("fds", "Famicom Disk System"),
            ("snes", "Super Famicom"),
            ("n64", "Nintendo 64"),
            ("gb", "Game Boy"),
            ("gbc", "Game Boy Color"),
            ("gba", "Game Boy Advance"),
            ("sg1000", "SG-1000"),
            ("mastersystem", "Master System"),
            ("gamegear", "Game Gear"),
            ("megadrive", "Mega Drive"),
            ("megacd", "Mega CD"),
            ("32x", "Mega 32X"),
            ("saturn", "Saturn"),
            ("psx", "PlayStation"),
            ("pcengine", "PC Engine"),
            ("pcenginecd", "PC Engine CD"),
            ("supergrafx", "SuperGrafx"),
            ("ngp", "Neo Geo Pocket"),
            ("ngpc", "Neo Geo Pocket Color"),
            ("wonderswan", "WonderSwan"),
            ("wonderswancolor", "WonderSwan Color"),
            ("atari2600", "Atari 2600"),
            ("coleco", "ColecoVision"),
            ("msx", "MSX"),
            ("msx2", "MSX2"),
        ],
        asks: &["fds", "gba", "megacd", "saturn", "psx", "pcenginecd", "ngp", "ngpc", "coleco", "msx", "msx2"],
        takes: &[
            "nes", "unf", "unif", "fds", "sfc", "smc", "swc", "fig", "n64", "z64", "v64", "gb", "gbc", "gba", "sg",
            "sms", "gg", "md", "gen", "32x", "pce", "sgx", "ngp", "ngc", "ngpc", "ws", "wsc", "a26", "bin", "col",
            "rom", "cue", "chd", "zip",
        ],
        always: &["--no-file-prompt"],
        whole_screen: &["--fullscreen"],
        before: &[],
    },
    Emulator {
        id: "mesen",
        name: "Mesen",
        // (Not at Flathub, winget or Homebrew.)
        flathub: "",
        winget: "",
        cask: "",
        flatpak: "",
        sees: Sees::All,
        linux: &["mesen", "Mesen"],
        appimage: &["mesen"],
        windows: &["Mesen/Mesen.exe"],
        mac: "Mesen.app",
        plays: &[
            ("nes", ""),
            ("fds", ""),
            ("snes", ""),
            ("gb", ""),
            ("gbc", ""),
            ("gba", ""),
            ("pcengine", ""),
            ("pcenginecd", ""),
            ("supergrafx", ""),
            ("mastersystem", ""),
            ("gamegear", ""),
            ("sg1000", ""),
            ("coleco", ""),
            ("wonderswan", ""),
            ("wonderswancolor", ""),
        ],
        asks: &["fds", "pcenginecd", "coleco", "gba"],
        takes: &[
            "nes", "unf", "unif", "fds", "sfc", "smc", "swc", "fig", "gb", "gbc", "gba", "pce", "sgx", "cue", "sms",
            "gg", "sg", "col", "ws", "wsc", "zip", "7z",
        ],
        always: &[],
        whole_screen: &["--fullscreen"],
        before: &[],
    },
]; // (not shown)

/// The emulator of this id.
pub fn emulator(id: &str) -> Option<&'static Emulator> {
    EMULATORS.iter().find(|emulator| emulator.id == id)
}

/// Where this device's programs may be: what [`retroarch::Places`] says, and folders that
/// hold programs of other kinds.
#[derive(Debug, Clone)]
pub struct Places<'a> {
    pub usual: retroarch::Places<'a>,
    /// Where AppImages are kept, on Windows where programs are installed or unpacked (and
    /// winget's own folder, which it does that in for some), and on a Mac the Applications
    /// folders. See [`folders_of_programs`].
    pub apps: &'a [PathBuf],
}

/// The folders for [`Places::apps`] on this device; `applications` is where Crumpet puts
/// AppImages.
pub fn folders_of_programs(home: &Path, applications: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = match On::here() {
        Some(On::Linux) => {
            let own = ["Applications", "AppImages", ".local/bin", "Emulation/tools/launchers"]; // (not shown)
            own.iter().map(|folder| home.join(folder)).collect()
        }
        Some(On::Windows) => {
            let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
            let all = ["ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(var); // (not shown)
            let own = var("LOCALAPPDATA").map(|folder| folder.join("Programs")); // (not shown)
            let deck = var("APPDATA").map(|folder| folder.join("EmuDeck/Emulators")); // (not shown)
                                                                                      // (Its own, for one person and for everybody.)
            let winget = var("LOCALAPPDATA").map(|folder| folder.join("Microsoft/WinGet")); // (not shown)
            let winget = winget.into_iter().chain(var("ProgramFiles").map(|folder| folder.join("WinGet"))); // (not shown)
            all.chain(own).chain(deck).chain([home.join("Emulators")]).chain(winget).collect()
            // (not shown)
        }
        Some(On::Mac) => vec!["/Applications".into(), home.join("Applications")],
        None => Vec::new(),
    };
    folders.insert(0, applications.to_path_buf());
    let mut seen = HashSet::new();
    folders.retain(|folder| seen.insert(folder.clone()));
    folders
}

/// How it is here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    Flatpak,
    /// A Mac's bundle, which the system is asked to open.
    Bundle,
    Program,
}

/// An emulator that is on this device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub emulator: &'static Emulator,
    on: On,
    how: How,
    /// The program itself (for a Flatpak, `flatpak`; for a bundle, `open`).
    pub(super) program: PathBuf,
    /// The bundle, for a Mac.
    bundle: PathBuf,
    home: PathBuf,
    files: Files,
}

/// What is known of the files from the console that a program asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Files {
    There,
    NotThere(Lacks),
    /// Where it keeps them here is not known.
    NotTold,
}

/// What a program looks for and does not find.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lacks {
    pub folder: PathBuf,
}

/// Why this program cannot start this game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Not {
    /// It plays no games of that system, or does not open such a file.
    Its,
    /// The game's own list names files that are not there.
    Without(Vec<String>),
    /// It is a folder, and which of these programs in it starts the game is not plain.
    Unclear(Vec<String>),
}

/// Those that are here, in the order of [`EMULATORS`].
pub fn find(places: &Places) -> Vec<Installed> {
    On::here().map(|on| find_on(on, places)).unwrap_or_default()
}

pub(super) fn find_on(on: On, places: &Places) -> Vec<Installed> {
    EMULATORS.iter().filter_map(|emulator| emulator.find(on, places)).collect()
}

/// Can this file be run?
fn runs(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    path.is_file()
}

/// Is there a thing of exactly this name? A Mac takes "CEmu.app" (a pocket calculator)
/// for "Cemu.app".
///
/// Windows does the same, and has a game's file sharer in `Ares.exe`.
fn exactly(path: &Path) -> bool {
    let beside = path.parent().and_then(|folder| std::fs::read_dir(folder).ok());
    beside.into_iter().flatten().flatten().any(|entry| Some(entry.file_name().as_os_str()) == path.file_name())
}

/// Of files or folders whose names differ in a version, the newest: 2.10 comes after 2.9.
fn newest(of: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let name = |path: &PathBuf| path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    of.max_by(|one, other| crate::version::compare_deb(&name(one), &name(other)))
}

impl Emulator {
    /// Where Crumpet can get it for this device.
    pub fn get(&self) -> Option<AppId> {
        self.get_on(On::here()?)
    }

    pub(super) fn get_on(&self, on: On) -> Option<AppId> {
        let (source, key) = match on {
            On::Linux => (SourceKind::Flathub, self.flathub),
            On::Windows => (SourceKind::Winget, self.winget),
            On::Mac => (SourceKind::Homebrew, self.cask),
        };
        (!key.is_empty()).then(|| AppId::new(source, key))
    }

    /// Whether there is one for such a device at all.
    pub(super) fn is_for(&self, on: On) -> bool {
        match on {
            On::Linux => !self.linux.is_empty(),
            On::Windows => !self.windows.is_empty(),
            On::Mac => !self.mac.is_empty(),
        }
    }

    pub fn plays(&self, system: &str) -> bool {
        self.plays.iter().any(|(key, _)| *key == system)
    }

    /// Whether it plays that system's games only with files from the console itself.
    pub fn asks(&self, system: &str) -> bool {
        self.asks.contains(&system)
    }

    /// Whether it plays the games of many systems, and is made for none of them alone.
    pub(super) fn plays_many(&self) -> bool {
        self.plays.len() > 3
    }

    /// Whether it opens this game, as far as its file's name says.
    pub(super) fn opens(&self, game: &Found) -> bool {
        let takes = |path: &Path| self.takes.contains(&ending(path).as_str());
        // (A list stands for the files in it.)
        game.path.is_dir() || takes(&game.path) || in_list(&game.path).iter().any(|part| takes(part))
    }

    fn find(&'static self, on: On, places: &Places) -> Option<Installed> {
        let usual = &places.usual;
        let made = |how: How, program: PathBuf| Installed {
            emulator: self,
            on,
            how,
            program,
            bundle: PathBuf::new(),
            home: usual.home.to_path_buf(),
            files: Files::NotTold,
        };
        let on_path = |name: &str| usual.programs.iter().map(|folder| folder.join(name)).find(|path| runs(path));
        let mut found = match on {
            On::Linux => {
                let packed = usual.flatpak_roots.iter().any(|root| root.join("app").join(self.flatpak).is_dir());
                // (Debian puts games where not every PATH leads.)
                let more = ["usr/games", "usr/local/games"].map(|folder| usual.root.join(folder)); // (not shown)
                let aside = |name: &str| more.iter().map(|folder| folder.join(name)).find(|path| runs(path));
                if packed && !self.flatpak.is_empty() {
                    made(How::Flatpak, usual.flatpak.to_path_buf())
                } else {
                    let own = self.linux.iter().find_map(|name| on_path(name).or_else(|| aside(name)));
                    made(How::Program, own.or_else(|| self.appimage(places.apps))?)
                }
            }
            On::Windows => {
                let mut installed = places.apps.iter().flat_map(|apps| self.windows.iter().map(|file| apps.join(file)));
                let on_path = || {
                    let mut paths = usual.programs.iter().flat_map(|folder| self.exes().map(|exe| folder.join(exe)));
                    paths.find_map(|path| self.of_windows(path))
                };
                let program = installed.find_map(|path| self.of_windows(path));
                let program = program.or_else(|| places.apps.iter().find_map(|folder| self.of_winget(folder)));
                made(How::Program, program.or_else(on_path)?)
            }
            On::Mac => {
                let bundle = places.apps.iter().map(|apps| apps.join(self.mac)).find(|bundle| exactly(bundle));
                match bundle.filter(|_| !self.mac.is_empty()) {
                    Some(bundle) => Installed { bundle, ..made(How::Bundle, "/usr/bin/open".into()) },
                    // (Homebrew has some as programs for a terminal.)
                    None => made(How::Program, self.linux.iter().find_map(|name| on_path(name))?),
                }
            }
        };
        found.files = found.look_for_files(on, usual);
        Some(found)
    }

    /// What its program for Windows is called.
    fn exes(&self) -> impl Iterator<Item = &'static Path> {
        self.windows.iter().filter_map(|file| Some(Path::new(Path::new(file).file_name()?)))
    }

    /// This file, if it is its program for Windows; where it is a link, what that leads to,
    /// as the program looks for its own files beside itself.
    fn of_windows(&self, path: PathBuf) -> Option<PathBuf> {
        // (Not only a file: Windows would take "CEmu.exe" for it as well.)
        if !path.is_file() || !exactly(&path) {
            return None;
        }
        let path = std::fs::read_link(&path).ok().filter(|real| real.is_absolute()).unwrap_or(path);
        // A program to share files is called Ares as well: ares has these beside it.
        let its = |name: &str| path.with_file_name(name).exists();
        (self.id != "ares" || ["Shaders", "Database", "settings.bml"].into_iter().any(its)).then_some(path)
        // (not shown)
    }

    /// Where winget unpacked it, of a program that has no installer: under its id in
    /// `Packages`, as a rule in a folder named after the version. The folder for `Links` to
    /// such programs is on the PATH, but not on that of an app that ran before there was
    /// one. [As the packages at winget and its own code have it; not run.]
    fn of_winget(&self, folder: &Path) -> Option<PathBuf> {
        let begins = format!("{}_", self.winget.to_lowercase());
        let inside = |folder: &Path| -> Vec<PathBuf> {
            let entries = std::fs::read_dir(folder).into_iter().flatten().flatten().take(10_000);
            entries.map(|entry| entry.path()).filter(|path| path.is_dir()).collect()
        };
        let its = |path: &PathBuf| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            !self.winget.is_empty() && name.starts_with(&begins)
        };
        let has = |folder: &PathBuf| self.exes().find_map(|exe| self.of_windows(folder.join(exe)));
        let of = |package: PathBuf| {
            let deeper = || newest(inside(&package).into_iter().filter(|folder| has(folder).is_some()));
            has(&package).or_else(|| has(&deeper()?))
        };
        let mut packages = inside(&folder.join("Packages")).into_iter().filter(its); // (not shown)
        packages.find_map(of).or_else(|| has(&folder.join("Links"))) // (not shown)
    }

    /// Its AppImage in one of these folders: of several, the newest as they are numbered.
    fn appimage(&self, folders: &[PathBuf]) -> Option<PathBuf> {
        let is = |path: &PathBuf| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            let begins = |start: &&str| {
                name.strip_prefix(*start).is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphabetic()))
            };
            name.ends_with(".appimage") && self.appimage.iter().any(begins) && runs(path)
        };
        let of = |folder: &PathBuf| {
            let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
            newest(entries.map(|entry| entry.path()).filter(is))
        };
        folders.iter().find_map(of)
    }
}

/// `path` as it lies beside a list, if it stays in the list's folder.
fn stays(list: &Path, path: &Path) -> bool {
    let folder = list.parent().unwrap_or(Path::new(""));
    path.strip_prefix(folder).is_ok_and(|rest| {
        rest.components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
            && rest.components().next().is_some()
    })
}

/// The files named in a file that is a list of them; none where it is no list.
fn in_list(path: &Path) -> Vec<PathBuf> {
    if LISTS.contains(&ending(path).as_str()) {
        parts(path)
    } else {
        Vec::new()
    }
}

/// The files a game's list names, in its order, with those that the lists among them name.
/// (An `.m3u` may name `.cue` files.) What lies outside of a list's own folder is left out:
/// nothing is looked for there. Each list is read once, however often it is named, and of
/// all of them no more than [`super::PARTS`] files.
pub(super) fn made_of(game: &Path) -> Vec<PathBuf> {
    fn look(list: &Path, deep: usize, read: &mut HashSet<PathBuf>, made: &mut Vec<PathBuf>) {
        if deep > 2 || !read.insert(list.to_path_buf()) {
            return;
        }
        for part in in_list(list).into_iter().filter(|part| stays(list, part)) {
            if made.len() >= super::PARTS {
                return;
            }
            made.push(part.clone());
            look(&part, deep + 1, read, made);
        }
    }
    let mut made = Vec::new();
    look(game, 0, &mut HashSet::new(), &mut made);
    made
}

/// The files a game on disc is made of beyond the one that is started, that are not
/// there; each by its name, once: a list names a file again for every track in it. (One
/// that was not looked for is not said to be missing.)
pub(super) fn missing_parts(game: &Path) -> Vec<String> {
    let missing = made_of(game).into_iter().filter(|part| !part.is_file());
    let names = missing.map(|part| part.file_name().unwrap_or(part.as_os_str()).to_string_lossy().to_string());
    let mut said = HashSet::new();
    names.filter(|name| said.insert(name.clone())).take(100).collect()
}

impl Installed {
    fn takes(&self, path: &Path) -> bool {
        self.emulator.takes.contains(&ending(path).as_str())
    }

    /// The file it is handed for a game: the game's own, or where it does not open lists
    /// (PCSX2 no `.cue`, Flycast no `.m3u`) the first of the files in it that it does.
    fn handed(&self, path: &Path) -> Option<PathBuf> {
        if self.takes(path) {
            return Some(path.to_path_buf());
        }
        made_of(path).into_iter().find(|part| self.takes(part) && part.is_file())
    }

    /// The program and its arguments for this game, on the whole screen where asked.
    /// `chosen` is the file in a game's folder that the person said starts it.
    pub fn start(&self, game: &Found, whole_screen: bool, chosen: Option<&str>) -> Result<(PathBuf, Vec<String>), Not> {
        let emulator = self.emulator;
        let word = emulator.plays.iter().find(|(key, _)| *key == game.system.key).ok_or(Not::Its)?.1;
        let missing = missing_parts(&game.path);
        if !missing.is_empty() {
            return Err(Not::Without(missing));
        }
        let folder = game.path.is_dir();
        let text = |path: &Path| path.to_str().map(String::from).ok_or(Not::Its);
        let own = |words: &[&str]| words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
        let mut args = own(emulator.always);
        if whole_screen {
            args.extend(own(emulator.whole_screen));
        }
        // What the program has to be shown, where it is kept from the person's files.
        let mut shown = game.path.parent().unwrap_or(&game.path).to_path_buf();
        match emulator.id {
            "scummvm" => {
                let place = if folder { game.path.clone() } else { shown.clone() };
                args.push(format!("--path={}", text(&place)?));
                // A game's short word where one is written down, else what ScummVM itself
                // finds in the folder.
                let mut said = Vec::new();
                if let Some(file) = (!folder).then(|| std::fs::File::open(&game.path).ok()).flatten() {
                    let _ = file.take(100).read_to_end(&mut said);
                }
                let said = String::from_utf8_lossy(&said).trim().to_string();
                let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_');
                let is_word = !said.is_empty() && !said.starts_with('-') && said.chars().all(plain);
                args.push(if is_word { said } else { "--auto-detect".into() });
                shown = place;
            }
            "dosbox" => {
                let file = match folder {
                    true => {
                        let programs = folders::programs(&game.path);
                        let name = |path: &PathBuf| path.file_name().unwrap_or_default().to_string_lossy().to_string();
                        let said = programs.iter().find(|file| Some(name(file).as_str()) == chosen).cloned();
                        said.or_else(|| folders::starts_dos(&game.path))
                            .ok_or_else(|| Not::Unclear(programs.iter().map(name).collect()))?
                    }
                    false => self.handed(&game.path).ok_or(Not::Its)?,
                };
                args.push(text(&file)?);
                shown = file.parent().unwrap_or(&file).to_path_buf();
            }
            "mame" => {
                self.handed(&game.path).ok_or(Not::Its)?;
                let place = text(&shown)?;
                let called = super::stem(&game.path);
                // (It reads several folders out of this, parted by `;`, and a name after `$`,
                // on Windows between `%`, as one the system has a value for. And a game that
                // begins with "-" would be an option: it can write files.)
                let for_system = if self.on == On::Windows { '%' } else { '$' };
                if place.contains([';', for_system]) || called.starts_with('-') {
                    return Err(Not::Its);
                }
                if !whole_screen {
                    args.push("-window".into());
                }
                args.extend(["-rompath".into(), place, called]);
            }
            _ => {
                let file = match (folder, game.system.key) {
                    (true, "ps3") => folders::starts_ps3(&game.path),
                    (true, "wiiu") => folders::starts_wiiu(&game.path),
                    (true, _) => None,
                    (false, _) => self.handed(&game.path),
                };
                if !word.is_empty() {
                    args.extend(["--system".into(), word.to_string()]);
                }
                args.extend(own(emulator.before));
                args.push(text(&file.ok_or(Not::Its)?)?);
                if folder {
                    shown = game.path.clone();
                }
            }
        }
        // (An argument that is a path is whole, and so begins with no "-". A path that is
        // not would be read from wherever the program thinks it is.)
        if !game.path.is_absolute() {
            return Err(Not::Its);
        }
        let mut before = Vec::new();
        match self.how {
            How::Flatpak => {
                before.push("run".to_string());
                // Where a link leads is what it has to be shown too, of a folder or of the
                // game's own file: it would see the link, and nothing behind it.
                let real = |path: &Path| std::fs::canonicalize(path).ok();
                let mut places = vec![shown.clone()];
                places.extend(real(&shown));
                places.extend(real(&game.path).filter(|file| !places.iter().any(|place| file.starts_with(place))));
                places.dedup();
                let homes = [Some(self.home.clone()), real(&self.home)];
                let sees = |place: &PathBuf| match emulator.sees {
                    Sees::All => true,
                    Sees::Home => homes.iter().flatten().any(|home| place.starts_with(home)),
                    Sees::Nothing => false,
                };
                for place in places.iter().filter(|place| !sees(place)) {
                    // For this once. (Not only to read: some keep a game's saves beside it.)
                    let place = text(place)?.replace('\\', "\\\\").replace(':', "\\:");
                    before.push(format!("--filesystem={place}")); // (not shown)
                }
                before.push(emulator.flatpak.to_string());
            }
            // A new one, waited for, so that it is known when the game ends.
            How::Bundle => before.extend(["-W".into(), "-n".into(), "-a".into(), text(&self.bundle)?, "--args".into()]),
            How::Program => {}
        }
        Ok((self.program.clone(), before.into_iter().chain(args).collect()))
    }

    /// Where it looks for files from the console, if they are known not to be there.
    pub fn lacks(&self, system: &str) -> Option<&Lacks> {
        match &self.files {
            Files::NotThere(lacks) if self.emulator.asks(system) => Some(lacks),
            _ => None,
        }
    }

    /// Whether it is known if what it needs of the console is there.
    pub fn is_sure(&self) -> bool {
        self.files != Files::NotTold
    }

    /// Only whether files are there is looked at, never what is in them. [Where each looks
    /// is as its source has it; for DuckStation, ares and Mesen it is not looked for, nor
    /// for PCSX2 on Windows, nor for any on a Mac.]
    fn look_for_files(&self, on: On, places: &retroarch::Places) -> Files {
        let sandbox = places.home.join(".var/app").join(self.emulator.flatpak);
        let beside = self.program.parent().unwrap_or(Path::new("")).to_path_buf();
        let (config, data) = match (self.how, on) {
            (How::Flatpak, _) => (sandbox.join("config"), sandbox.join("data")),
            (_, On::Linux) => (places.config.to_path_buf(), places.home.join(".local/share")),
            _ => (places.config.to_path_buf(), places.config.to_path_buf()),
        };
        let filled = |folder: &Path| std::fs::read_dir(folder).is_ok_and(|entries| entries.flatten().next().is_some());
        let settings =
            |file: PathBuf| retroarch::settings(&String::from_utf8_lossy(&std::fs::read(file).unwrap_or_default()));
        let files = |there: bool, folder: PathBuf| match there {
            true => Files::There,
            false => Files::NotThere(Lacks { folder }),
        };
        match (self.emulator.id, on) {
            ("pcsx2", On::Linux) => {
                let base = config.join("PCSX2");
                let said = settings(base.join("inis/PCSX2.ini"));
                let folder = base.join(said.get("Bios").map_or("bios", String::as_str));
                files(filled(&folder), folder)
            }
            ("rpcs3", On::Linux | On::Windows) => {
                let base = match on {
                    // (A folder of that name beside it is where it keeps everything.)
                    _ if beside.join("portable").is_dir() => beside.join("portable"),
                    On::Windows => beside,
                    _ => config.join("rpcs3"),
                };
                let folder = base.join("dev_flash");
                files(filled(&folder.join("sys/external")), folder)
            }
            ("xemu", On::Linux | On::Windows) => {
                let base = data.join("xemu/xemu");
                let own = beside.join("xemu.toml");
                let file = if on == On::Windows && own.is_file() { own } else { base.join("xemu.toml") };
                let said = settings(file);
                // (TOML has a text between ' as well as between ".)
                let there = |name: &str| {
                    let path = said.get(name).map(|path| path.trim_matches('\'')).unwrap_or_default();
                    !path.is_empty() && Path::new(path).is_file()
                };
                files(["bootrom_path", "flashrom_path", "hdd_path"].into_iter().all(there), base)
                // (not shown)
            }
            _ => Files::NotTold,
        }
    }
}
