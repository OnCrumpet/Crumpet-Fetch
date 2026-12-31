//! Games that other programs on this device installed or keep, and starting them.
//!
//! Heroic, Lutris, Bottles, Steam's "non-Steam games", itch's app, and on Windows and the
//! Mac the launchers of Epic, GOG, EA, Ubisoft, Blizzard, Rockstar, Riot, Amazon, Legacy
//! Games and Microsoft each write down on the disk what they have installed. That is
//! read here, and nothing else: no account is asked for, nothing is fetched, and none of
//! those programs is started to be asked. Each game is started the way its own program
//! does it for a shortcut on the desktop.
//!
//! A game whose store Crumpet knows goes by the store's own id, so that it is one with the
//! same game in the person's account. Any other goes by [`SourceKind::Elsewhere`], whose key
//! names the program and what that calls the game (`lutris/5`). (The kind is not called after
//! launchers: [`SourceKind::Launchers`] is the list of makers' games kept by hand.) Either way
//! [`games::Copy::through`](crate::games::Copy) says which program has it: Crumpet did
//! not install it, and can neither update nor remove it.
//!
//! All of it is one source to the person, on or off as a whole
//! ([`Catalog::games_elsewhere`](crate::Catalog::games_elsewhere)). A program that is gone and
//! left its list behind shows nothing.
//!
//! **Files that hold another program's passwords or tokens are not read**, also where
//! something of use stands beside them. So these are not known here:
//!
//! * itch's database (`butler.db`, which holds the key to the account): only games in
//!   itch's own folder are found, by the receipt that lies with each;
//! * the Humble App's settings (its list of games, and a key of the account's);
//! * Lutris's settings (which may hold a key to Steam): a database moved elsewhere is
//!   not found;
//! * GOG Galaxy's and Heroic's own notes of who is signed in.
//!
//! What is read may be broken, or written by somebody who means harm: a file is read up to
//! [`MOST_BYTES`] (or [`MOST_OF_A_LIBRARY`]), an entry that makes no sense is left out and the rest is kept, a
//! path in it is not followed out of its folder, and nothing of it is ever put on a
//! shell's line.

mod bottles;
mod epic;
mod gog;
mod heroic;
mod itch;
mod lutris;
pub mod registry;
mod steam;
mod windows;

use crate::dirs::Dirs;
use crate::games::Copy;
use crate::launchers;
use crate::model::{AppId, SourceKind};
use crate::platform::Os;
use crate::told::{Action, First, Told};
use registry::Registry;
use std::path::{Component, Path, PathBuf};

/// The largest file read. (What is read takes many times its size in memory.)
pub const MOST_BYTES: u64 = 8 * 1024 * 1024;
/// The same for a list of everything an account owns, with all a store says of each:
/// Lutris's database and Heroic's list of Amazon's games.
pub const MOST_OF_A_LIBRARY: u64 = 64 * 1024 * 1024;
/// So many entries of one list, and so many folders in one, are looked at.
const MOST_ENTRIES: usize = 20_000;
/// The longest name shown, in letters.
const LONGEST_NAME: usize = 200;

/// A program that keeps games.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Launcher {
    Heroic,
    Lutris,
    /// Steam, for the games the person added to it themselves.
    Steam,
    Bottles,
    Epic,
    GogGalaxy,
    Ea,
    Ubisoft,
    BattleNet,
    Rockstar,
    Riot,
    Amazon,
    Itch,
    LegacyGames,
    /// Microsoft's own: the Xbox app and the Microsoft Store.
    Xbox,
}

impl Launcher {
    pub const ALL: [Launcher; 15] = {
        use Launcher::*;
        [
            Heroic,
            Lutris,
            Steam,
            Bottles,
            Epic,
            GogGalaxy,
            Ea,
            Ubisoft,
            BattleNet,
            Rockstar,
            Riot,
            Amazon,
            Itch,
            LegacyGames,
            Xbox,
        ]
    };

    /// The word for it in an id. These are in lists people have saved: they stay.
    pub fn word(self) -> &'static str {
        match self {
            Launcher::Heroic => "heroic",
            Launcher::Lutris => "lutris",
            Launcher::Steam => "steam",
            Launcher::Bottles => "bottles",
            Launcher::Epic => "epic",
            Launcher::GogGalaxy => "gog-galaxy",
            Launcher::Ea => "ea",
            Launcher::Ubisoft => "ubisoft",
            Launcher::BattleNet => "battle-net",
            Launcher::Rockstar => "rockstar",
            Launcher::Riot => "riot",
            Launcher::Amazon => "amazon",
            Launcher::Itch => "itch",
            Launcher::LegacyGames => "legacy-games",
            Launcher::Xbox => "xbox",
        }
    }

    /// What it is called, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Launcher::Heroic => "Heroic",
            Launcher::Lutris => "Lutris",
            Launcher::Steam => "Steam",
            Launcher::Bottles => "Bottles",
            Launcher::Epic => "Epic Games Launcher",         // (not shown)
            Launcher::GogGalaxy => "GOG Galaxy",             // (not shown)
            Launcher::Ea => "EA app",                        // (not shown)
            Launcher::Ubisoft => "Ubisoft Connect",          // (not shown)
            Launcher::BattleNet => "Battle.net",             // (not shown)
            Launcher::Rockstar => "Rockstar Games Launcher", // (not shown)
            Launcher::Riot => "Riot Client",                 // (not shown)
            Launcher::Amazon => "Amazon Games",              // (not shown)
            Launcher::Itch => "itch",                        // (not shown)
            Launcher::LegacyGames => "Legacy Games",         // (not shown)
            Launcher::Xbox => "Xbox app",                    // (not shown)
        }
    }

    /// Its id at Flathub, where it is there. (Each from the manifest it is built from.)
    pub fn flatpak(self) -> Option<&'static str> {
        Some(match self {
            Launcher::Heroic => "com.heroicgameslauncher.hgl",
            Launcher::Lutris => "net.lutris.Lutris",
            Launcher::Steam => "com.valvesoftware.Steam",
            Launcher::Bottles => "com.usebottles.bottles",
            Launcher::Itch => "io.itch.itch",
            _ => return None,
        })
    }

    /// The kind of address it answers to: `heroic` of `heroic://launch/…`.
    fn scheme(self) -> Option<&'static str> {
        Some(match self {
            Launcher::Heroic => "heroic",
            Launcher::Steam => "steam",
            Launcher::Epic => "com.epicgames.launcher",
            Launcher::Ea => "origin2",
            Launcher::Ubisoft => "uplay",
            Launcher::Amazon => "amazon-games",
            Launcher::Itch => "itch",
            _ => return None,
        })
    }

    /// What its program is called on Linux, where it is on the PATH.
    fn programs(self) -> &'static [&'static str] {
        match self {
            Launcher::Heroic => &["heroic"],
            Launcher::Lutris => &["lutris"],
            Launcher::Steam => &["steam"],
            Launcher::Bottles => &["bottles-cli"],
            _ => &[],
        }
    }

    /// The app on a Mac, and the program inside it where that is started itself.
    fn bundle(self) -> Option<(&'static str, Option<&'static str>)> {
        Some(match self {
            Launcher::Heroic => ("Heroic.app", None),
            Launcher::Steam => ("Steam.app", None),
            Launcher::Epic => ("Epic Games Launcher.app", None), // (not shown)
            Launcher::Itch => ("itch.app", None),
            Launcher::GogGalaxy => ("GOG Galaxy.app", None), // (not shown)
            Launcher::BattleNet => ("Battle.net.app", Some("Battle.net")), // (not shown)
            _ => return None,
        })
    }

    /// The page it is installed from on such a device, where one is known. [Of the
    /// others no id could be checked when this was written, so none is given.]
    pub fn page(self, os: Os) -> Option<AppId> {
        let program = match self {
            Launcher::BattleNet => launchers::program("battle-net"),
            Launcher::Ubisoft => launchers::program("ubisoft-connect"),
            Launcher::Ea => launchers::program("ea-app"),
            Launcher::Rockstar => launchers::program("rockstar-games"),
            _ => None,
        };
        let winget = match self {
            Launcher::Epic => Some("EpicGames.EpicGamesLauncher"),
            Launcher::Itch => Some("ItchIo.Itch"),
            Launcher::Steam => Some("Valve.Steam"),
            _ => program.map(|program| program.winget),
        };
        match os {
            Os::Linux => self.flatpak().map(|id| AppId::new(SourceKind::Flathub, id)),
            Os::Windows => winget.map(|id| AppId::new(SourceKind::Winget, id)),
            Os::MacOs => program.and_then(|p| p.cask).map(|cask| AppId::new(SourceKind::Homebrew, cask)),
            Os::Android | Os::Ios => None,
        }
    }
}

/// Is this a key of [`SourceKind::Elsewhere`]: a program known here, and what it calls the
/// game?
pub fn key_ok(key: &str) -> bool {
    matches!(key.split_once('/'), Some((word, id))
        if Launcher::ALL.iter().any(|launcher| launcher.word() == word)
            && !id.is_empty()
            && id.len() <= 400
            && !id.chars().any(char::is_control))
}

/// How a program is asked for one of its games.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// By an address of its own kind.
    Address(String),
    /// By words it is started with.
    Words(Vec<String>),
    /// It is not: a made-up game of the demo's, whose number may be that of one of the
    /// person's own.
    Nothing,
}

/// The program that installed a copy of a game and starts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Through {
    pub launcher: Launcher,
    /// It is the program from Flathub that has it, which knows nothing of what the same
    /// program installed another way has.
    pub flatpak: bool,
    pub ask: Ask,
    /// The program to start, where what was read says where it is.
    pub program: Option<PathBuf>,
    /// Where the game itself is, where that is said.
    pub folder: Option<PathBuf>,
    /// Its name does not say which game it is: a person typed it (a shortcut in Steam, a
    /// program in Bottles, a game added to Heroic by hand), or it is a console's game, which
    /// bears the name of another. It is never taken for a store's game of that name.
    pub own_name: bool,
    /// The launcher can only be asked to show the game's page, where the person starts it:
    /// a client writes "Open in itch" there and not "Play".
    pub only_page: bool,
}

impl Through {
    pub(crate) fn new(launcher: Launcher, ask: Ask) -> Through {
        Through { launcher, flatpak: false, ask, program: None, folder: None, own_name: false, only_page: false }
    }

    /// The one line said where a game Crumpet installed has "Update" and "Uninstall".
    pub fn kept_by(&self) -> String {
        format!("Updated and removed in {}.", self.launcher.name())
    }
}

/// How a copy is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// A program, each of its words by itself. `folder` is where it is to be started, for one
    /// that looks for its files there.
    Program { program: PathBuf, args: Vec<String>, folder: Option<PathBuf> },
    /// An address to open with whatever the system opens such addresses with.
    Address(String),
}

/// Where all this is looked for: this device's folders, or a test's.
#[derive(Debug, Clone)]
pub struct Places {
    pub os: Os,
    pub home: PathBuf,
    /// Where programs keep settings: `~/.config`, `%APPDATA%`, `~/Library/Application Support`.
    pub config: PathBuf,
    /// Where they keep the rest: `~/.local/share`; on Windows and the Mac as `config`.
    pub data: PathBuf,
    /// Windows' `%LOCALAPPDATA%`.
    pub local: PathBuf,
    /// What is everyone's: `%PROGRAMDATA%`; on a Mac `/Users/Shared`.
    pub shared: PathBuf,
    /// Windows' own folder.
    pub windows: PathBuf,
    /// Where the apps are: on a Mac the apps, on Linux the entries of the desktop's menu
    /// (without Flatpak's).
    pub applications: Vec<PathBuf>,
    /// The folders programs are looked for in (the PATH).
    pub programs: Vec<PathBuf>,
    pub flatpak: PathBuf,
    pub flatpak_roots: Vec<PathBuf>,
    pub steam_roots: Vec<PathBuf>,
    /// The Steam account signed in to in Crumpet, whose shortcuts are meant. `None` for
    /// the account that used Steam last on this device.
    pub steamid: Option<String>,
    /// Where games Crumpet installed are: a shortcut to one of them is not another game.
    pub own: Vec<PathBuf>,
    pub registry: Registry,
    /// The makers' launchers and their games, by whose codes a game found gets the id
    /// it has in Crumpet.
    pub launchers: Vec<launchers::Launcher>,
}

impl Places {
    /// This device's. [`Places::steamid`] and [`Places::own`] are for the caller to fill.
    pub fn here(dirs: &Dirs) -> Places {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let os = this_system();
        let home = var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_default();
        let config = dirs.config.parent().map(Path::to_path_buf).unwrap_or_default();
        let data = match os {
            Os::Linux => dirs.menu.parent().map(Path::to_path_buf).unwrap_or_default(),
            _ => config.clone(),
        };
        let applications = match os {
            Os::MacOs => vec![PathBuf::from("/Applications"), home.join("Applications")], // (not shown)
            Os::Linux => {
                let shared = std::env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
                let shared = std::env::split_paths(&shared).filter(|dir| dir.is_absolute());
                let menus = std::iter::once(data.clone()).chain(shared).map(|dir| dir.join("applications"));
                menus.filter(|dir| !dir.components().any(|part| part.as_os_str() == "flatpak")).collect()
            }
            _ => Vec::new(),
        };
        Places {
            os,
            local: var("LOCALAPPDATA").unwrap_or_default(),
            shared: match os {
                Os::MacOs => PathBuf::from("/Users/Shared"), // (not shown)
                _ => var("PROGRAMDATA").unwrap_or_default(),
            },
            windows: var("SystemRoot").unwrap_or_default(), // (not shown)
            applications,
            programs: match os {
                // (Where Debian and Ubuntu put Lutris, and where Snap puts Steam. Neither is on
                // every PATH there.)
                Os::Linux => {
                    dirs.programs.iter().cloned().chain(["/usr/games".into(), "/snap/bin".into()]).collect()
                    // (not shown)
                }
                _ => dirs.programs.clone(),
            },
            flatpak: dirs.flatpak.clone(),
            flatpak_roots: dirs.flatpak_roots.clone(),
            steam_roots: crate::source::steam::roots(os),
            steamid: None,
            own: Vec::new(),
            registry: Registry::here(&dirs.cache),
            launchers: launchers::bundled(),
            home,
            config,
            data,
        }
    }

    /// Where a Flatpak keeps its own things.
    fn sandbox(&self, launcher: Launcher) -> PathBuf {
        self.home.join(".var/app").join(launcher.flatpak().unwrap_or("none"))
    }

    /// A launcher's app on a Mac, and what inside it is started.
    fn bundle(&self, launcher: Launcher) -> Option<(PathBuf, Option<&'static str>)> {
        let (named, inside) = launcher.bundle()?;
        let mut apps = self.applications.iter().map(|dir| dir.join(named));
        apps.find(|bundle| bundle.is_dir()).map(|bundle| (bundle, inside))
    }

    fn on_path(&self, names: &[&str]) -> Option<PathBuf> {
        names.iter().flat_map(|name| self.programs.iter().map(move |dir| dir.join(name))).find(|path| path.is_file())
    }

    /// Does a program that was not installed with Flatpak open addresses of this kind?
    fn opened(&self, scheme: &str) -> bool {
        match self.os {
            // (Where Windows would not say, the launcher is not said to be gone.)
            Os::Windows => self.registry.has(&format!("HKEY_CLASSES_ROOT\\{scheme}")).unwrap_or(true), // (not shown)
            Os::MacOs => false,
            _ => {
                let said = format!("x-scheme-handler/{scheme}");
                let entries = self.applications.iter().flat_map(|dir| files_in(dir));
                entries.filter(|path| path.extension().is_some_and(|end| end == "desktop")).any(|path| {
                    let text = read_file(&path, MOST_BYTES).ok().flatten().unwrap_or_default();
                    let text = String::from_utf8_lossy(&text);
                    let types = text.lines().filter_map(|line| line.strip_prefix("MimeType="));
                    types.flat_map(|types| types.split(';')).any(|one| one.trim() == said)
                })
            }
        }
    }
}

fn this_system() -> Os {
    match std::env::consts::OS {
        "windows" => Os::Windows,
        "macos" => Os::MacOs,
        "android" => Os::Android,
        "ios" => Os::Ios,
        _ => Os::Linux,
    }
}

/// What was found on this device.
#[derive(Debug, Clone, Default)]
pub struct Found {
    /// For [`crate::games::joined`]. Each is installed.
    pub copies: Vec<Copy>,
    /// What could not be read, though it is there or may be: a program's games are missing
    /// for it. A file, or on Windows a key of the registry.
    pub unread: Vec<(Launcher, PathBuf)>,
}

/// Is there anything to look for on such a device?
pub fn offered_on(os: Os) -> bool {
    matches!(os, Os::Linux | Os::Windows | Os::MacOs)
}

/// Every game other programs on this device have. Reads the disk (and on Windows runs
/// `reg`): not to be waited for by an interface.
pub fn look(places: &Places) -> Found {
    let mut finder = Finder { places, found: Found::default() };
    if !offered_on(places.os) {
        return finder.found;
    }
    epic::find(&mut finder);
    gog::find(&mut finder);
    windows::find(&mut finder);
    itch::find(&mut finder);
    heroic::find(&mut finder);
    lutris::find(&mut finder);
    bottles::find(&mut finder);
    // Last, since a shortcut in Steam to any of the above is no other game.
    steam::find(&mut finder);
    // What nothing here can start: its program is gone. (Whether one is here is asked once,
    // not for each of its games.)
    let mut asked = std::collections::HashMap::new();
    finder.found.copies.retain(|copy| {
        copy.through.as_ref().is_some_and(|through| {
            let which = (through.launcher, through.flatpak, through.program.clone());
            *asked.entry(which).or_insert_with(|| how(places, through).is_some())
        })
    });
    finder.found
}

/// How a copy is started, or in plain words why it cannot be ([`why_not`]).
pub fn start(places: &Places, through: &Through) -> crate::error::Result<Start> {
    match why_not(places, through) {
        Some(told) => Err(told.into()),
        None => how(places, through).ok_or_else(|| gone(places, through).into()),
    }
}

/// Why a copy cannot be started, or `None` where it can.
pub fn why_not(places: &Places, through: &Through) -> Option<Told> {
    if through.folder.as_ref().is_some_and(|folder| !folder.exists()) {
        let told = Told::new("{name} is not where it was installed any more.")
            .plain("This game is not where it was installed any more.")
            .detail(format!("{} had put it in a folder that is not there now.", through.launcher.name()));
        return Some(told);
    }
    how(places, through).is_none().then(|| gone(places, through))
}

/// What is said where the launcher itself is not here.
fn gone(places: &Places, through: &Through) -> Told {
    let launcher = through.launcher;
    let told = Told::new(format!("{} was not found on this device.", launcher.name()))
        .detail(format!("The game was installed with {} and starts only through it.", launcher.name()));
    // (To be put in, and then gone on with: see `First`.)
    match launcher.page(places.os) {
        Some(page) => {
            let first = First { name: launcher.name().to_string(), any: vec![page], ..First::default() };
            told.action(Action::InstallFirst(first))
        }
        None => told,
    }
}

fn how(places: &Places, through: &Through) -> Option<Start> {
    let launcher = through.launcher;
    if through.ask == Ask::Nothing {
        // (Does nothing, wherever there is one, as the demo's console games.)
        return Some(Start::Program { program: PathBuf::from("true"), args: Vec::new(), folder: None });
    }
    let words = || match &through.ask {
        Ask::Address(address) => vec![address.clone()],
        Ask::Words(words) => words.clone(),
        Ask::Nothing => Vec::new(),
    };
    let run = |program: PathBuf| Some(Start::Program { program, args: words(), folder: None });
    let from_flathub =
        launcher.flatpak().filter(|id| crate::source::flathub::can_be_started(&places.flatpak_roots, id));
    if launcher == Launcher::Steam {
        // Whoever opens Steam's address hands it to its own program first and to the Flatpak
        // next. So where both are here, the Flatpak's games are asked of it by name: the
        // other Steam knows nothing of them.
        let program = places.on_path(launcher.programs());
        if through.flatpak && program.is_some() {
            let id = from_flathub?.to_string();
            let args = ["run".to_string(), id].into_iter().chain(words()).collect();
            return Some(Start::Program { program: places.flatpak.clone(), args, folder: None });
        }
        // (Else only its address: whoever opens it knows to wait for a Steam that is starting.)
        let here = match (through.flatpak, places.os) {
            (true, _) => from_flathub.is_some(),
            (false, Os::Windows) => places.steam_roots.iter().any(|root| root.join("steam.exe").is_file()),
            (false, Os::MacOs) => places.bundle(launcher).is_some(),
            _ => program.is_some(),
        };
        // (A menu entry alone is no match for a Flatpak, which would get the address.)
        let opened = || !through.flatpak && from_flathub.is_none() && places.opened("steam");
        return match &through.ask {
            Ask::Address(address) if here || opened() => Some(Start::Address(address.clone())),
            _ => None,
        };
    }
    if through.flatpak {
        let mut args = vec!["run".to_string()];
        if launcher == Launcher::Bottles {
            args.push("--command=bottles-cli".to_string());
        }
        args.push(from_flathub?.to_string());
        args.extend(words());
        return Some(Start::Program { program: places.flatpak.clone(), args, folder: None });
    }
    if let Some(program) = &through.program {
        // (The game itself: every other one is a launcher, which knows its own folder.)
        let folder = through.folder.clone().filter(|_| launcher == Launcher::LegacyGames);
        return program.is_file().then(|| Start::Program { program: program.clone(), args: words(), folder });
    }
    if places.os == Os::MacOs {
        let (bundle, inside) = places.bundle(launcher)?;
        return match (inside, &through.ask) {
            (_, Ask::Address(address)) => Some(Start::Address(address.clone())),
            (Some(program), _) => run(bundle.join("Contents/MacOS").join(program)), // (not shown)
            (None, _) => None,
        };
    }
    if let Some(program) = places.on_path(launcher.programs()) {
        return run(program);
    }
    match &through.ask {
        Ask::Address(address) if launcher.scheme().is_some_and(|scheme| places.opened(scheme)) => {
            Some(Start::Address(address.clone()))
        }
        _ => None,
    }
}

/// What the search has, and what each part of it uses.
struct Finder<'a> {
    places: &'a Places,
    found: Found,
}

impl Finder<'_> {
    /// A file's bytes. `None` where there is none; one that is there and cannot be read
    /// is noted.
    fn read(&mut self, launcher: Launcher, path: &Path) -> Option<Vec<u8>> {
        self.read_of(launcher, path, MOST_BYTES)
    }

    fn read_of(&mut self, launcher: Launcher, path: &Path, most: u64) -> Option<Vec<u8>> {
        read_file(path, most).unwrap_or_else(|_| {
            self.unread(launcher, path);
            None
        })
    }

    fn unread(&mut self, launcher: Launcher, path: &Path) {
        self.found.unread.push((launcher, path.to_path_buf()));
    }

    /// What the registry has under a key. Where it would not say, that is noted for the
    /// launchers whose games are looked for there.
    fn registry(&mut self, launchers: &[Launcher], key: &str) -> Vec<registry::Section> {
        self.places.registry.under(key).unwrap_or_else(|_| {
            launchers.iter().for_each(|launcher| self.unread(*launcher, Path::new(key)));
            Vec::new()
        })
    }

    fn json(&mut self, launcher: Launcher, path: &Path) -> Option<serde_json::Value> {
        self.json_of(launcher, path, MOST_BYTES)
    }

    fn json_of(&mut self, launcher: Launcher, path: &Path, most: u64) -> Option<serde_json::Value> {
        let bytes = self.read_of(launcher, path, most)?;
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        let read = serde_json::from_slice(bytes);
        if read.is_err() {
            self.unread(launcher, path);
        }
        read.ok()
    }

    /// Another game: installed, unless its folder is known and gone.
    fn add(&mut self, id: AppId, name: &str, through: Through) -> Option<&mut Copy> {
        let name = clean(name);
        let gone = through.folder.as_ref().is_some_and(|folder| !folder.exists());
        if name.is_empty() || gone || !crate::model::valid_key(id.source, &id.key) {
            return None;
        }
        let mut copy = Copy::new(id.source, id.key, name);
        copy.installed = true;
        copy.through = Some(through);
        self.found.copies.push(copy);
        self.found.copies.last_mut()
    }
}

/// The id of a game no store Crumpet knows has an id for. (The program from Flathub counts
/// its games by itself: its fifth is another than the fifth of the one beside it.)
fn id_at(launcher: Launcher, flatpak: bool, id: &str) -> AppId {
    let kept = if flatpak { "flatpak:" } else { "" };
    AppId::new(SourceKind::Elsewhere, format!("{}/{kept}{id}", launcher.word()))
}

fn folder_name(folder: &Path) -> String {
    folder.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// The bytes of an ordinary file of no more than `most`. `Ok(None)` where there is nothing
/// by that name.
fn read_file(path: &Path, most: u64) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::{Error, ErrorKind, Read};
    let about = match std::fs::metadata(path) {
        Ok(about) => about,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => return Ok(None),
        Err(e) => return Err(e),
    };
    // (Not a pipe, which would be waited for.)
    if !about.is_file() || about.len() > most {
        return Err(Error::from(ErrorKind::InvalidData));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(most).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

/// What is in a folder, by name, so that it comes out the same each time.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten().take(MOST_ENTRIES);
    let mut paths: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

fn folders_in(folder: &Path) -> Vec<PathBuf> {
    files_in(folder).into_iter().filter(|path| path.is_dir()).collect()
}

/// A name as it is shown: on one line, and no longer than a name is.
fn clean(name: &str) -> String {
    let spaced: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let name: String = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    name.chars().take(LONGEST_NAME).collect()
}

/// A file or folder named inside `folder` by what was read, where it does not lead out of
/// it.
fn inside(folder: &Path, named: &str) -> Option<PathBuf> {
    let named = named.replace('\\', "/");
    let named = Path::new(&named);
    let within = named.components().all(|part| matches!(part, Component::Normal(_)));
    // (A colon is a drive, or on Windows a hidden part of another file.)
    (within && !named.as_os_str().is_empty() && !named.to_string_lossy().contains(':')).then(|| folder.join(named))
}

/// A path somebody else wrote down, where it is a whole one.
fn whole_path(said: &str) -> Option<PathBuf> {
    let said = said.trim();
    (!said.is_empty() && Path::new(said).is_absolute()).then(|| PathBuf::from(said))
}

/// A picture as a copy of a game names one, where the file is there.
fn picture(path: Option<PathBuf>) -> String {
    path.filter(|path| path.is_file()).map(|path| path.display().to_string()).unwrap_or_default()
}

/// Seconds since the Unix epoch, of a time as JSON files have it (`2026-12-01T10:00:00Z`).
/// (Every one read here is in UTC.)
fn unix_of(time: &str) -> u64 {
    let read = || {
        let days = crate::model::days_from_date(time)?;
        let mut parts = time.get(11..19)?.split(':').map(|part| part.parse::<u64>().ok());
        let (hours, minutes, seconds) = (parts.next()??, parts.next()??, parts.next()??);
        Some(u64::try_from(days).ok()? * 86_400 + hours.min(23) * 3600 + minutes.min(59) * 60 + seconds.min(60))
    };
    read().unwrap_or(0)
}

/// Seconds, of a number of hours or minutes that may be nonsense.
fn seconds(number: f64, each: f64) -> u64 {
    let seconds = number * each;
    // (A hundred years: more is no time anybody played.)
    if seconds.is_finite() && (0.0..3.2e9).contains(&seconds) {
        seconds as u64
    } else {
        0
    }
}

/// The text at a key of a JSON object, or "".
fn said<'a>(value: &'a serde_json::Value, key: &str) -> &'a str {
    value.get(key).and_then(|value| value.as_str()).unwrap_or("")
}

/// The entries of a list, or none.
fn listed(value: Option<&serde_json::Value>) -> impl Iterator<Item = &serde_json::Value> {
    value.and_then(|value| value.as_array()).into_iter().flatten().take(MOST_ENTRIES)
}

/// Is this a plain word: nothing in it means anything to an address or a command?
fn plain_word(word: &str) -> bool {
    (1..=200).contains(&word.len())
        && !word.starts_with('-')
        && word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

#[cfg(test)]
mod tests;
