//! Where the games that add-ons go into are on this device. Only looked at here: nothing
//! is written, and nothing of another launcher's is changed.

use super::{Kept, Told};
use crate::install::Dirs;
use crumpet_fetch::addons::{Place, Warcraft, BALATRO, HOLLOW_KNIGHT, KERBAL};
use crumpet_fetch::error::Result;
use crumpet_fetch::model::AppId;
use crumpet_fetch::platform::{Os, Platform};
use crumpet_fetch::source::steam;
use std::path::{Path, PathBuf};

/// Which game a folder holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Game {
    /// World of Warcraft, and which of its versions are in the folder.
    Warcraft(Vec<Warcraft>),
    /// A game from Steam, by its number there: one made with Unity, or Balatro.
    Steam(u64),
    /// Luanti, from anywhere. The folder is the one it keeps what is the person's in.
    Luanti,
}

/// Which system the game in a folder is built for, and how it runs here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Build {
    Windows,
    /// Built for Windows, and run on Linux by Proton.
    Proton,
    Linux,
    Mac,
}

/// A game on this device, for add-ons to go into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameFolder {
    pub game: Game,
    pub name: String,
    pub path: PathBuf,
    pub build: Build,
    /// Where the game reads its mods, for one that does so outside its own folder: Balatro's
    /// are below the folder that it saves to. (That is made when the game first starts.)
    pub mods: Option<PathBuf>,
    /// The person said where it is (see [`super::remember_folder`]).
    pub chosen: bool,
}

const WARCRAFT: &str = "World of Warcraft"; // (not shown)

/// The places games are looked for in, in one value, so that a test can name its own.
#[derive(Debug, Clone)]
pub(super) struct Places {
    pub os: Os,
    /// Where World of Warcraft may be, each a folder that may not be there.
    pub warcraft: Vec<PathBuf>,
    /// Steam's `steamapps` folders.
    pub steam: Vec<PathBuf>,
    /// Where programs on Windows keep what is a person's: `%APPDATA%`.
    pub roaming: Option<PathBuf>,
    /// Where Luanti may keep a person's games and mods, each a folder that may not be there.
    pub luanti: Vec<PathBuf>,
}

impl Places {
    pub(super) fn of(dirs: &Dirs, platform: &Platform) -> Places {
        let steam = steam::default_libraries(platform.os);
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let warcraft = match platform.os {
            Os::Windows => {
                let named = ["ProgramFiles(x86)", "ProgramFiles"].iter().filter_map(|name| var(name)); // (not shown)
                let mut roots: Vec<PathBuf> = named.collect();
                // (Not every letter: a drive on the network that is away takes long to say so.)
                for drive in 'C'..='G' {
                    let drive = PathBuf::from(format!("{drive}:\\")); // (not shown)
                    let below = ["Program Files (x86)", "Program Files", "Games"].map(|name| drive.join(name)); // (not shown)
                    roots.push(drive);
                    roots.extend(below);
                }
                roots.into_iter().map(|root| root.join(WARCRAFT)).collect()
            }
            Os::MacOs => vec![Path::new("/Applications").join(WARCRAFT)], // (not shown)
            Os::Linux => {
                let home = var("HOME").unwrap_or_default();
                in_prefixes(&prefixes(&crate::winrun::root(dirs), &home, &steam))
            }
            _ => Vec::new(),
        };
        let roaming = var("APPDATA"); // (not shown)
        let said = ["LUANTI_USER_PATH", "MINETEST_USER_PATH"].iter().find_map(|name| var(name)); // (not shown)
        let luanti = luanti_folders(platform.os, &var("HOME").unwrap_or_default(), roaming.as_deref(), said); // (not shown)
        Places { os: platform.os, warcraft, steam, roaming, luanti }
    }
}

/// Where Luanti keeps what is the person's. `said`: the folder named to it, which it then
/// uses in place of its usual one; each Flatpak has its own all the same.
/// \[As its code has it (`src/porting.cpp`), and the two Flatpaks' own manifests, read on
/// 2026-12-29. On Windows, one that was unpacked and not installed keeps it beside itself,
/// and is not found.\]
pub(super) fn luanti_folders(os: Os, home: &Path, roaming: Option<&Path>, said: Option<PathBuf>) -> Vec<PathBuf> {
    let usual = match os {
        Os::Windows => roaming.map(|roaming| roaming.join("Minetest")), // (not shown)
        Os::MacOs => Some(home.join("Library/Application Support/minetest")), // (not shown)
        _ => Some(home.join(".minetest")),                              // (not shown)
    };
    let mut found: Vec<PathBuf> = said.or(usual).into_iter().collect();
    if os == Os::Linux {
        let flatpaks = ["org.luanti.luanti", "net.minetest.Minetest"]; // (not shown)
        found.extend(flatpaks.map(|id| home.join(".var/app").join(id).join(".minetest")));
        // (not shown)
    }
    found
}

/// Luanti's folders that are here: Luanti makes one the first time it starts.
fn luanti(places: &Places) -> Vec<GameFolder> {
    let build = match places.os {
        Os::Windows => Build::Windows,
        Os::MacOs => Build::Mac,
        _ => Build::Linux,
    };
    let here = places.luanti.iter().filter(|path| path.is_dir());
    here.map(|path| GameFolder {
        game: Game::Luanti,
        name: "Luanti".to_string(), // (not shown)
        path: path.clone(),
        build,
        mods: None,
        chosen: false,
    })
    .collect()
}

/// The Windows folders ("prefixes") of programs on Linux: Crumpet's own, and where other
/// launchers keep theirs unless told otherwise.
/// \[Where each keeps them is as its documentation says. None was tried with the game.\]
pub(super) fn prefixes(own: &Path, home: &Path, steam: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = vec![home.join(".wine")]; // (not shown)
    let inside = |folder: PathBuf| -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> =
            std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        all.sort();
        all
    };
    found.extend(inside(own.to_path_buf()).into_iter().map(|folder| folder.join("prefix"))); // (not shown)
    let others = [
        "Games",                                                // (not shown) Lutris
        "Games/Heroic/Prefixes",                                // (not shown)
        "Games/Heroic/Prefixes/default",                        // (not shown)
        ".local/share/bottles/bottles",                         // (not shown)
        ".var/app/com.usebottles.bottles/data/bottles/bottles", // (not shown)
        ".local/share/wineprefixes",                            // (not shown)
        "Faugus",                                               // (not shown)
    ];
    let steam = steam.iter().map(|library| library.join("compatdata")); // (not shown)
    for folder in others.iter().map(|other| home.join(other)).chain(steam).flat_map(inside) {
        // (Proton keeps its Windows one folder further down.)
        found.push(folder.join("pfx")); // (not shown)
        found.push(folder);
    }
    found.retain(|prefix| prefix.join("drive_c").is_dir()); // (not shown)
    found
}

/// Where World of Warcraft would be in each of these.
pub(super) fn in_prefixes(prefixes: &[PathBuf]) -> Vec<PathBuf> {
    let below = ["Program Files (x86)", "Program Files", "Games", ""]; // (not shown)
    prefixes.iter().flat_map(|prefix| below.map(|name| prefix.join("drive_c").join(name).join(WARCRAFT))).collect()
}

/// The names in a folder, as they are written on the disk.
fn names_in(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter_map(|entry| entry.file_name().into_string().ok()).collect()
}

/// The versions of World of Warcraft in this folder: each has the game's program in it. A
/// folder of the right name alone is left behind by an uninstall, with the person's
/// settings in it.
pub(super) fn warcraft_in(folder: &Path) -> Vec<Warcraft> {
    const PROGRAMS: [&str; 4] = ["wow.exe", "wowclassic.exe", "wow-arm64.exe", "wowclassic-arm64.exe"]; // (not shown)
    const MAC: [&str; 2] = ["world of warcraft.app", "world of warcraft classic.app"]; // (not shown)
    let has = |version: &Warcraft| {
        let folder = folder.join(version.folder());
        names_in(&folder).iter().any(|name| {
            let (low, path) = (name.to_lowercase(), folder.join(name));
            (PROGRAMS.contains(&low.as_str()) && path.is_file()) || (MAC.contains(&low.as_str()) && path.is_dir())
        })
    };
    Warcraft::ALL.into_iter().filter(has).collect()
}

/// A game made with Unity in this folder: what it is built for and its program. Unity
/// keeps a game's data in a folder named after the program.
pub(super) fn unity_in(folder: &Path, os: Os) -> Option<(Build, PathBuf)> {
    let names = names_in(folder);
    let data = "_Data"; // (not shown)
    let windows = if os == Os::Linux { Build::Proton } else { Build::Windows };
    let on_windows = names.iter().filter_map(|name| name.strip_suffix(data)).find_map(|game| {
        let program = names.iter().find(|name| name.eq_ignore_ascii_case(&format!("{game}.exe")))?;
        Some((windows, folder.join(program)))
    });
    let on_linux = || {
        names.iter().filter_map(|name| name.strip_suffix(data)).find_map(|game| {
            let program = [".x86_64", ".x86", ""].map(|end| folder.join(format!("{game}{end}"))); // (not shown)
            Some((Build::Linux, program.into_iter().find(|program| program.is_file())?))
        })
    };
    let on_a_mac = || {
        let app = names.iter().map(|name| folder.join(name)).find(|app| {
            app.extension().is_some_and(|end| end == "app") && app.join("Contents/Resources/Data").is_dir()
            // (not shown)
        })?;
        Some((Build::Mac, app))
    };
    on_windows.or_else(on_linux).or_else(on_a_mac)
}

/// Balatro in this folder: what it is built for and its program. (It is made with LÖVE.)
fn balatro_in(folder: &Path, os: Os) -> Option<(Build, PathBuf)> {
    let windows = if os == Os::Linux { Build::Proton } else { Build::Windows };
    let (program, app) = (folder.join("Balatro.exe"), folder.join("Balatro.app")); // (not shown)
    match (program.is_file(), app.is_dir()) {
        (true, _) => Some((windows, program)),
        (_, true) => Some((Build::Mac, app)),
        _ => None,
    }
}

/// Kerbal Space Program in this folder. (Its launcher beside it is made with Unity as well.)
fn kerbal_in(folder: &Path, os: Os) -> Option<(Build, PathBuf)> {
    let windows = if os == Os::Linux { Build::Proton } else { Build::Windows };
    let all = [("KSP_x64.exe", windows), ("KSP.x86_64", Build::Linux), ("KSP.app", Build::Mac)]; // (not shown)
    all.into_iter().map(|(name, build)| (build, folder.join(name))).find(|(_, program)| program.exists())
}

/// Which version of Kerbal Space Program is in this folder, as its own words for the person
/// begin (`Version 1.12.5`).
/// \[CKAN's program reads it there too. Not tried with the game.\]
pub(super) fn kerbal_version(folder: &Path) -> Option<String> {
    let words = std::fs::read(folder.join(super::as_spelled(folder, "readme.txt"))).ok()?; // (not shown)
    let words = String::from_utf8_lossy(&words);
    let version = words.lines().find_map(|line| line.trim_start_matches('\u{feff}').strip_prefix("Version "))?; // (not shown)
    let version = version.trim().split(|c: char| !(c.is_ascii_digit() || c == '.')).next()?;
    (version.split('.').count() >= 2).then(|| version.to_string())
}

/// The game of this number at Steam in this folder: what it is built for and its program.
pub(super) fn program_in(folder: &Path, os: Os, number: u64) -> Option<(Build, PathBuf)> {
    match number {
        BALATRO => balatro_in(folder, os),
        KERBAL => kerbal_in(folder, os),
        _ => unity_in(folder, os),
    }
}

/// Where a game made with Unity has the libraries it runs, from its folder.
pub(super) fn managed(build: Build, program: &Path) -> Option<String> {
    let name = |path: Option<&std::ffi::OsStr>| Some(path?.to_str()?.to_string());
    Some(match build {
        Build::Mac => format!("{}/Contents/Resources/Data/Managed", name(program.file_name())?), // (not shown)
        _ => format!("{}_Data/Managed", name(program.file_stem())?),                             // (not shown)
    })
}

/// The library of a game made with Unity that is the game's own code.
pub(super) const CODE: &str = "Assembly-CSharp.dll"; // (not shown)

/// Does this library of the game's hold `name`? As it holds the names of what is in it, or as
/// it holds words that it shows (two bytes to a letter).
pub(super) fn code_holds(code: &Path, name: &str) -> bool {
    /// Hollow Knight's is 4 MB.
    const MOST: u64 = 64 * 1024 * 1024;
    if !std::fs::metadata(code).is_ok_and(|there| there.is_file() && there.len() <= MOST) {
        return false;
    }
    let Ok(code) = std::fs::read(code) else { return false };
    let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [name.as_bytes(), &wide].iter().any(|name| code.windows(name.len()).any(|some| some == *name))
}

/// Is Hollow Knight's Modding API in the game in this folder?
pub(super) fn modding_api_is_in(folder: &Path, build: Build) -> bool {
    let os = if build == Build::Proton { Os::Linux } else { Os::Windows };
    let code =
        unity_in(folder, os).and_then(|(build, program)| Some(folder.join(managed(build, &program)?).join(CODE)));
    code.is_some_and(|code| code_holds(&code, "ModHooks")) // (not shown)
}

/// The folder Balatro saves to: LÖVE's, for a game of that name.
/// \[As Lovely's instructions have it, read on 2026-12-29. Not tried with the game.\]
fn balatro_saves(places: &Places, folder: &Path, build: Build) -> Option<PathBuf> {
    let roaming = match build {
        Build::Windows => places.roaming.clone()?,
        // (Proton's Windows for a game is in the same library as the game.)
        Build::Proton => {
            folder.parent()?.parent()?.join(format!("compatdata/{BALATRO}/pfx/drive_c/users/steamuser/AppData/Roaming"))
        } // (not shown)
        Build::Linux | Build::Mac => return None,
    };
    Some(roaming.join("Balatro")) // (not shown)
}

fn warcraft(places: &Places, chosen: &[PathBuf]) -> Vec<GameFolder> {
    let build = match places.os {
        Os::Windows => Build::Windows,
        Os::MacOs => Build::Mac,
        _ => Build::Proton,
    };
    let mut seen: Vec<PathBuf> = Vec::new();
    let all = chosen.iter().map(|path| (path, true)).chain(places.warcraft.iter().map(|path| (path, false)));
    all.filter_map(|(path, chosen)| {
        let versions = warcraft_in(path);
        // (One folder can be reached by several ways: Steam's own is linked to.)
        let real = std::fs::canonicalize(path).ok().filter(|real| !versions.is_empty() && !seen.contains(real))?;
        seen.push(real);
        let name = WARCRAFT.to_string();
        Some(GameFolder { game: Game::Warcraft(versions), name, path: path.clone(), build, mods: None, chosen })
    })
    .collect()
}

fn from_steam(places: &Places, number: u64) -> Option<GameFolder> {
    let (path, name) = steam::installed_folder(&places.steam, &number.to_string())?;
    let (build, _) = program_in(&path, places.os, number)?;
    let mods = if number == BALATRO { balatro_saves(places, &path, build) } else { None };
    Some(GameFolder { game: Game::Steam(number), name, path, build, mods, chosen: false })
}

/// Where the game that `place` names is on this device: none, one, or several (World of
/// Warcraft in two launchers, Luanti as a Flatpak and as a package). Balatro and Luanti have
/// a folder for mods only once they have been started.
pub fn find_game(dirs: &Dirs, platform: &Platform, place: &Place) -> Vec<GameFolder> {
    find_in(&Places::of(dirs, platform), &chosen(dirs), place)
}

pub(super) fn find_in(places: &Places, chosen: &[PathBuf], place: &Place) -> Vec<GameFolder> {
    match place {
        Place::Warcraft(_) => warcraft(places, chosen),
        Place::BepInEx(number) | Place::BepInExItself(number) => from_steam(places, *number).into_iter().collect(),
        Place::Balatro { .. } | Place::Lovely => from_steam(places, BALATRO).into_iter().collect(),
        Place::HollowKnight { .. } | Place::HollowKnightApi { .. } => {
            from_steam(places, HOLLOW_KNIGHT).into_iter().collect()
        }
        Place::Kerbal(_) => from_steam(places, KERBAL).into_iter().collect(),
        Place::Luanti { .. } => luanti(places),
    }
}

/// Every game on this device that add-ons can go into: World of Warcraft, Luanti, and Steam's
/// games made with Unity and Balatro. (Whether anybody publishes add-ons for one is for finding to say.)
pub fn games_here(dirs: &Dirs, platform: &Platform) -> Vec<GameFolder> {
    all_in(&Places::of(dirs, platform), &chosen(dirs))
}

/// Is this game, which has community add-ons (see [`crumpet_fetch::addons::games::game`]), on
/// this device? Also one that no store here installed: World of Warcraft from Battle.net's own
/// installer, or in a folder the person chose.
pub fn is_here(dirs: &Dirs, platform: &Platform, game: &AppId) -> bool {
    crumpet_fetch::addons::games::game(game)
        .is_some_and(|game| games_here(dirs, platform).iter().any(|folder| is_of(folder, game)))
}

pub(super) fn is_of(folder: &GameFolder, game: &crumpet_fetch::addons::games::Game) -> bool {
    match folder.game {
        Game::Steam(number) => game.steam() == Some(number),
        Game::Warcraft(_) | Game::Luanti => folder.name == game.name,
    }
}

pub(super) fn all_in(places: &Places, chosen: &[PathBuf]) -> Vec<GameFolder> {
    let steams = steam::installed_games(&places.steam);
    let numbers = steams.iter().filter_map(|(id, _)| id.parse().ok());
    let others = warcraft(places, chosen).into_iter().chain(luanti(places));
    others.chain(numbers.filter_map(|number| from_steam(places, number))).collect()
}

/// The folders the person chose. (With a list that cannot be read, the usual places are
/// still looked in; installing says what is wrong.)
fn chosen(dirs: &Dirs) -> Vec<PathBuf> {
    Kept::open(dirs).map(|kept| kept.folders).unwrap_or_default()
}

/// The World of Warcraft that somebody means by `path`: that folder, the one it is in, or
/// one inside it. People choose `_retail_`, or the folder all their games are in.
pub(super) fn meant_by(path: &Path) -> Result<PathBuf> {
    let near = [Some(path.to_path_buf()), Some(path.join(WARCRAFT))];
    let above = path.ancestors().skip(1).take(3).map(|folder| Some(folder.to_path_buf()));
    near.into_iter().chain(above).flatten().find(|folder| !warcraft_in(folder).is_empty()).ok_or_else(|| {
        Told::new("World of Warcraft isn't in that folder.")
            .detail("Choose the folder that has _retail_, _classic_ or _classic_era_ in it, with the game installed.")
            .into()
    })
}
