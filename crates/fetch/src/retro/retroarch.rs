//! RetroArch on this device: where it is, which cores it has, and the command that
//! starts a game in it.
//!
//! RetroArch is given a core and a game (`retroarch -L core.so game`,
//! <https://docs.libretro.com/guides/cli-intro>). Which core plays what is said by the
//! notes it keeps beside its cores (`*.info`); which folders it uses, by its settings
//! (`retroarch.cfg`) where they say, else as its own code has them
//! (`frontend/drivers/platform_unix.c`). All of it is only read, never written; a core that
//! is not here is said with where to fetch it ([`CoreToFetch`]).
//!
//! On Linux it is looked for from Flathub and the system's packages, on Windows where its
//! installer puts it and on the PATH, on a Mac in the Applications folders. Android is
//! left out: an app there cannot see another's cores, nor hand it a core and a game.
//! Steam's own RetroArch is not looked for: its guide says it cannot be handed a file
//! with a space in its name. [Where it keeps things on Windows and macOS is as its own
//! code has it (`platform_win32.c`, `platform_darwin.m`, `configuration.c`, read
//! 2026-12-29); not run on either.]

use super::{ending, stem, systems, Found, System, ARCHIVES};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub(super) const FLATPAK: &str = "org.libretro.RetroArch"; // (not shown)

/// The systems it is looked for on, which each keep it in a way of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum On {
    Linux,
    Windows,
    Mac,
}

impl On {
    /// This one; `None` for a phone.
    pub(super) fn here() -> Option<On> {
        match std::env::consts::OS {
            "linux" => Some(On::Linux),
            "windows" => Some(On::Windows),
            "macos" => Some(On::Mac),
            _ => None,
        }
    }

    /// How the file of a core ends.
    fn core(self) -> &'static str {
        match self {
            On::Linux => "_libretro.so",
            On::Windows => "_libretro.dll", // (not shown)
            On::Mac => "_libretro.dylib",   // (not shown)
        }
    }

    /// Where RetroArch's makers keep the newest cores for this kind of computer: the folder
    /// its own menu fetches them from.
    fn cores_at(self) -> Option<String> {
        let path = match (self, std::env::consts::ARCH) {
            (On::Linux, "x86_64") => "linux/x86_64",
            (On::Linux, "aarch64") => "linux/aarch64",
            (On::Windows, "x86_64") => "windows/x86_64", // (not shown)
            (On::Mac, "x86_64") => "apple/osx/x86_64",
            (On::Mac, "aarch64") => "apple/osx/arm64",
            _ => return None,
        };
        Some(format!("https://buildbot.libretro.com/nightly/{path}/latest/"))
    }
}

/// A core, as its note describes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Core {
    /// `snes9x`, of `snes9x_libretro.so`.
    key: String,
    /// What RetroArch lists it as: "Nintendo - SNES / SFC (Snes9x)".
    title: String,
    /// Its folder in what RetroArch writes down.
    name: String,
    databases: Vec<String>,
    endings: Vec<String>,
    /// Files from the console itself that it cannot do without, in RetroArch's system folder.
    needs: Vec<String>,
    experimental: bool,
}

impl Core {
    fn read(key: &str, note: &str) -> Core {
        let said = settings(note);
        let get = |name: &str| said.get(name).cloned().unwrap_or_default();
        let list = |name: &str| get(name).split('|').filter(|part| !part.is_empty()).map(String::from).collect();
        let files = get("firmware_count").parse::<usize>().unwrap_or(0).min(64);
        Core {
            key: key.to_string(),
            title: get("display_name"),
            name: get("corename"),
            databases: list("database"),
            endings: list("supported_extensions"),
            needs: (0..files)
                .filter(|n| get(&format!("firmware{n}_opt")) != "true") // (not shown)
                .map(|n| get(&format!("firmware{n}_path"))) // (not shown)
                .filter(|path| !path.is_empty())
                .collect(),
            experimental: get("is_experimental") == "true",
        }
    }
}

/// Lines of `name = "value"`, as RetroArch's settings and its notes on cores have them.
pub(super) fn settings(text: &str) -> HashMap<String, String> {
    let line = |line: &str| {
        let (name, value) = line.trim().split_once('=')?;
        let value = value.trim();
        let value = match value.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next().unwrap_or_default(),
            None => value,
        };
        Some((name.trim().to_string(), value.to_string())).filter(|(name, _)| !name.starts_with('#'))
    };
    text.lines().filter_map(line).collect()
}

/// Where RetroArch may be: folders of this device, or a test's.
#[derive(Debug, Clone)]
pub struct Places<'a> {
    pub home: &'a Path,
    /// `~/.config`.
    pub config: &'a Path,
    /// Flatpak's installations, and its program.
    pub flatpak_roots: &'a [PathBuf],
    pub flatpak: &'a Path,
    /// Where programs are (the PATH).
    pub programs: &'a [PathBuf],
    /// `/`: what the system's packages put in `usr` and `etc` is under it.
    pub root: &'a Path,
}

/// RetroArch, as it is installed here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetroArch {
    on: On,
    program: PathBuf,
    before: Vec<String>,
    /// The cores that are here, each with its file.
    cores: Vec<(Core, PathBuf)>,
    /// Those there is a note of, here or not.
    known: Vec<Core>,
    system: PathBuf,
    pictures: PathBuf,
    logs: PathBuf,
    fetches_cores: bool,
    /// Where a core for it is fetched from, and where it keeps those it fetched.
    cores_at: Option<String>,
    cores_in: PathBuf,
}

/// Why a game cannot be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoCore {
    pub system: &'static System,
    /// The core to get (`bsnes`, of `bsnes_libretro.so`). Empty where none is known.
    pub core: &'static str,
    /// What the core to get is listed as in RetroArch.
    pub get: String,
    /// RetroArch can download it itself, from its menu. (Some systems switch that off
    /// and have packages for the cores.)
    pub in_retroarch: bool,
    /// It can be fetched for the person, who then need not look for it in that menu. Only one
    /// under a free licence, and only where RetroArch would fetch it too.
    pub fetch: Option<Box<CoreToFetch>>,
}

/// A core to fetch, as RetroArch's own menu does it (`crumpet_fetch_install::cores`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreToFetch {
    /// The folder on the web it is in, with the list of what is there.
    pub from: String,
    /// `mesen_libretro.so`; there it is packed, as `mesen_libretro.so.zip`.
    pub file: String,
    /// The folder RetroArch keeps its cores in.
    pub into: PathBuf,
}

impl CoreToFetch {
    /// Where it goes.
    pub fn path(&self) -> PathBuf {
        self.into.join(&self.file)
    }

    /// The person told RetroArch to leave this core as it is ("Core Lock" in its menu).
    pub fn is_locked(&self) -> bool {
        // (A file beside it says so: `mesen_libretro.lck`, or `mesen_libretro.so.lck` from a
        // RetroArch before 1.21. Read in its `core_info.c`.)
        let core = self.path();
        core.with_extension("lck").exists() || self.into.join(format!("{}.lck", self.file)).exists()
    }
}

/// A core that is here and plays some of the person's games.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreHere {
    /// Where a newer one would come from.
    pub core: CoreToFetch,
    /// The systems it plays games of, by name.
    pub systems: Vec<&'static str>,
}

/// What starts a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Files its core cannot do without and that are not in `folder`, where not one of
    /// those it asks for is.
    pub needs: Vec<String>,
    pub folder: PathBuf,
}

/// Where one RetroArch has its things.
struct Kept<'a> {
    on: On,
    /// Its settings, and most of the rest.
    base: &'a Path,
    /// Folders of the person's own: on a Mac in their Documents.
    papers: &'a Path,
    /// Its settings as installed for everybody, or read already.
    whole: &'a str,
    /// What it sees as its own files.
    inside: &'a Path,
    /// Further folders of cores.
    more: &'a [PathBuf],
}

/// The files in a folder with this ending, without it.
fn named(folder: &Path, end: &str) -> Vec<(String, PathBuf)> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| Some((entry.file_name().to_str()?.strip_suffix(end)?.to_string(), entry.path())))
        .collect();
    found.sort();
    found
}

/// Is this a program for Windows of 32 bits? (Its header says: Microsoft's "PE Format".)
fn is_of_32_bits(program: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let machine = || -> std::io::Result<[u8; 6]> {
        let mut file = std::fs::File::open(program)?;
        let (mut at, mut says) = ([0; 4], [0; 6]);
        file.seek(SeekFrom::Start(0x3c))?;
        file.read_exact(&mut at)?;
        file.seek(SeekFrom::Start(u32::from_le_bytes(at).into()))?;
        file.read_exact(&mut says)?;
        Ok(says)
    };
    machine().is_ok_and(|says| says == *b"PE\0\0\x4c\x01") // (not shown)
}

impl RetroArch {
    /// The RetroArch here; of two, the one that has more cores.
    pub fn find(places: &Places) -> Option<RetroArch> {
        Self::find_on(On::here()?, places)
    }

    pub(super) fn find_on(on: On, places: &Places) -> Option<RetroArch> {
        match on {
            On::Linux => {}
            On::Windows => return Self::of_windows(places),
            On::Mac => return Self::of_mac(places),
        }
        let system = places.programs.iter().map(|folder| folder.join("retroarch")).find(|program| program.is_file());
        let system = system.map(|program| Self::of_system(places, program));
        let flatpak = places.flatpak_roots.iter().map(|root| root.join("app").join(FLATPAK)).find(|app| app.is_dir());
        let flatpak = flatpak.map(|app| Self::of_flatpak(places, &app));
        // (Of equals `max_by_key` takes the last.)
        flatpak.into_iter().chain(system).max_by_key(|found| found.cores.len())
    }

    fn of_flatpak(places: &Places, app: &Path) -> RetroArch {
        let files = app.join("current").join("active").join("files");
        let base = places.home.join(".var/app").join(FLATPAK).join("config/retroarch");
        let whole = std::fs::read_to_string(files.join("etc/retroarch.cfg")).unwrap_or_default();
        let of = Kept { on: On::Linux, base: &base, papers: &base, whole: &whole, inside: &files, more: &[] };
        let mut found = Self::with(places, of);
        found.program = places.flatpak.to_path_buf();
        found.before = ["run", FLATPAK].map(String::from).into(); // (not shown)
        found
    }

    fn of_system(places: &Places, program: PathBuf) -> RetroArch {
        let whole = std::fs::read_to_string(places.root.join("etc/retroarch.cfg")).unwrap_or_default();
        // Where the packages of Arch, Fedora and Debian put cores.
        let usr = places.root.join("usr");
        let mut folders = vec![usr.join("lib/libretro"), usr.join("lib64/libretro")];
        let machine = std::env::consts::ARCH;
        folders.push(usr.join(format!("lib/{machine}-linux-gnu/libretro"))); // (not shown)
        let base = places.config.join("retroarch");
        let of = Kept { on: On::Linux, base: &base, papers: &base, whole: &whole, inside: places.root, more: &folders };
        let mut found = Self::with(places, of);
        found.program = program;
        found
    }

    /// On Windows everything is in the folder it was put in: its installer's own, or one
    /// that is on the PATH.
    fn of_windows(places: &Places) -> Option<RetroArch> {
        let usual = ["RetroArch-Win64", "RetroArch-Win32", "RetroArch", "Program Files/RetroArch"]; // (not shown)
        let usual = usual.iter().map(|folder| places.root.join(folder));
        let own = [places.home.join("scoop/apps/retroarch/current"), places.config.join("RetroArch")]; // (not shown)
        let folders = places.programs.iter().cloned().chain(usual).chain(own);
        let program = folders.map(|folder| folder.join("retroarch.exe")).find(|program| program.is_file())?; // (not shown)
        let folder = program.parent()?;
        // (Its settings are beside it, else in the person's own folder.)
        let whole = match folder.join("retroarch.cfg").is_file() {
            true => String::new(),
            false => std::fs::read_to_string(places.config.join("RetroArch/retroarch.cfg")).unwrap_or_default(),
        };
        let of = Kept { on: On::Windows, base: folder, papers: folder, whole: &whole, inside: folder, more: &[] };
        let mut found = Self::with(places, of);
        if is_of_32_bits(&program) {
            found.cores_at = None; // (It loads none of the cores fetched here.)
        }
        found.program = program;
        Some(found)
    }

    /// On a Mac the program is in the Applications folder, the cores and notes in the
    /// person's Library, and what is theirs in their Documents.
    fn of_mac(places: &Places) -> Option<RetroArch> {
        let inside = "Applications/RetroArch.app/Contents/MacOS/RetroArch"; // (not shown)
        let program = [places.root, places.home].map(|place| place.join(inside));
        let program = program.into_iter().find(|program| program.is_file())?;
        let base = places.home.join("Library/Application Support/RetroArch"); // (not shown)
        let papers = match base.join("portable.txt").exists() {
            true => base.clone(),
            false => places.home.join("Documents/RetroArch"), // (not shown)
        };
        let whole = std::fs::read_to_string(base.join("config/retroarch.cfg")).unwrap_or_default();
        let of = Kept { on: On::Mac, base: &base, papers: &papers, whole: &whole, inside: &base, more: &[] };
        let mut found = Self::with(places, of);
        found.program = program;
        Some(found)
    }

    fn with(places: &Places, of: Kept) -> RetroArch {
        let Kept { on, base, papers, whole, inside, more } = of;
        let mut said = settings(whole);
        said.extend(settings(&std::fs::read_to_string(base.join("retroarch.cfg")).unwrap_or_default()));
        let folder = |name: &str| -> Option<PathBuf> {
            let value = said.get(name).filter(|value| !matches!(value.as_str(), "" | "default"))?; // (not shown)
            Some(match value.strip_prefix("~/") {
                Some(rest) => places.home.join(rest),
                // (Flatpak shows a program its own files at `/app`.)
                // (And on Windows `:\cores` is the one beside the program.)
                None => match (value.strip_prefix("/app/"), value.strip_prefix(':')) {
                    (Some(rest), _) => inside.join(rest),
                    (_, Some(rest)) => inside.join(rest.replace('\\', "/").trim_start_matches('/')),
                    _ => PathBuf::from(value),
                },
            })
        };
        let own = |name: &str, usual: &str| folder(name).unwrap_or_else(|| base.join(usual));
        let cores = own("libretro_directory", "cores");
        let notes = [
            folder("libretro_info_path"),
            Some(places.root.join("usr/share/libretro/info")),
            Some(inside.join("share/libretro/info")),
            Some(base.join("info")),
            Some(cores.clone()),
        ];
        let known: Vec<Core> = notes
            .into_iter()
            .flatten()
            .map(|folder| named(&folder, "_libretro.info"))
            .find(|found| !found.is_empty())
            .unwrap_or_default()
            .into_iter()
            .map(|(key, path)| Core::read(&key, &String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default())))
            .collect();
        let mut here: Vec<(Core, PathBuf)> = Vec::new();
        for (key, path) in std::iter::once(&cores).chain(more).flat_map(|folder| named(folder, on.core())) {
            if here.iter().all(|(core, _)| core.key != key) {
                let note = known.iter().find(|core| core.key == key).cloned();
                here.push((note.unwrap_or(Core { key, ..Core::default() }), path));
            }
        }
        let theirs = |name: &str, usual: &str| folder(name).unwrap_or_else(|| papers.join(usual));
        RetroArch {
            on,
            program: PathBuf::new(),
            before: Vec::new(),
            cores: here,
            known,
            system: theirs("system_directory", "system"),
            pictures: own("thumbnails_directory", "thumbnails"),
            logs: folder("runtime_log_directory")
                .unwrap_or_else(|| theirs("playlist_directory", "playlists").join("logs")),
            fetches_cores: said.get("menu_show_core_updater").is_none_or(|on| on == "true"),
            cores_at: on.cores_at(),
            cores_in: cores,
        }
    }

    /// The core that plays it: of those here that do, one that has what it needs, then the
    /// one preferred.
    fn core(&self, game: &Found) -> Option<&(Core, PathBuf)> {
        let system = game.system;
        let ending = ending(&game.path);
        // (RetroArch unpacks a zip for a core that does not read one.)
        let reads = |core: &Core| ARCHIVES.contains(&ending.as_str()) || core.endings.contains(&ending);
        let preferred = |core: &Core| system.cores.iter().position(|key| *key == core.key);
        let plays = |core: &Core| match core.databases.is_empty() && core.endings.is_empty() {
            // Nothing is said of it here: by its name.
            true => preferred(core).is_some(),
            false => core.databases.iter().any(|name| name == system.database) && reads(core),
        };
        self.cores.iter().filter(|(core, _)| plays(core)).min_by_key(|(core, _)| {
            (!self.lacks(core).is_empty(), core.experimental, preferred(core).unwrap_or(usize::MAX), &core.key)
        })
    }

    /// What it needs, where nothing of it is there. (Of a console sold in several regions
    /// a core names a file for each, and one is enough for games from there.)
    fn lacks(&self, core: &Core) -> Vec<String> {
        match core.needs.iter().any(|file| self.system.join(file).exists()) {
            true => Vec::new(),
            false => core.needs.clone(),
        }
    }

    /// What starts this game, on the whole screen where asked; else which core to get.
    pub fn start(&self, game: &Found, whole_screen: bool) -> Result<Start, NoCore> {
        let Some((core, file)) = self.core(game) else {
            // The one preferred of those that read such a file, as far as that is known.
            let noted = |key: &&str| self.known.iter().find(|core| core.key == *key);
            let archive = ARCHIVES.contains(&ending(&game.path).as_str());
            let reads =
                |key: &&&str| noted(key).is_some_and(|core| archive || core.endings.contains(&ending(&game.path)));
            // (One under a free licence, where there is one: see `System::core_to_get`.)
            let free = |key: &&&str| systems::is_free(key);
            let keys = game.system.cores;
            let keys: Vec<&&str> = keys.iter().filter(free).chain(keys.iter().filter(|key| !free(key))).collect();
            // One that does without files from the console itself, before one that asks for them.
            let easy = |key: &&&str| noted(key).is_some_and(|core| self.lacks(core).is_empty());
            let known = || keys.iter().copied().filter(reads);
            let first = known().filter(free).find(easy).or_else(|| known().next()).or(keys.first().copied());
            let first = first.copied().unwrap_or_default();
            let noted = noted(&first).map(|core| core.title.clone());
            let ending = self.on.core();
            // (A folder that is not said in full would be one beside whatever is running.)
            let may = self.fetches_cores && self.cores_in.has_root() && !first.is_empty() && systems::is_free(first);
            let fetch = self.cores_at.clone().filter(|_| may);
            return Err(NoCore {
                system: game.system,
                core: first,
                get: noted.filter(|title| !title.is_empty()).unwrap_or_else(|| first.to_string()),
                in_retroarch: self.fetches_cores,
                fetch: fetch.map(|from| {
                    Box::new(CoreToFetch { from, file: format!("{first}{ending}"), into: self.cores_in.clone() })
                }),
            });
        };
        let mut args = self.before.clone();
        if whole_screen {
            args.push("--fullscreen".into()); // (not shown)
        }
        args.push("-L".into());
        args.extend([file, &game.path].map(|path| path.display().to_string()));
        Ok(Start { program: self.program.clone(), args, needs: self.lacks(core), folder: self.system.clone() })
    }

    /// The cores in RetroArch's own folder that play these games and that could be fetched
    /// again: by the same rules as one that is not here yet. Whose they are, the person's or
    /// a Crumpet app's, is not said here (`crumpet_fetch_install::cores::newer`).
    pub fn cores_of(&self, games: &[Found]) -> Vec<CoreHere> {
        let Some(from) = self.cores_at.as_ref().filter(|_| self.fetches_cores) else { return Vec::new() };
        let mut seen: Vec<(&str, String)> = Vec::new();
        let mut all: Vec<CoreHere> = Vec::new();
        for game in games {
            // (One game of each system and kind of file is enough: the others go by the same core.)
            let kind = (game.system.key, ending(&game.path));
            if seen.contains(&kind) {
                continue;
            }
            seen.push(kind);
            let Some((core, path)) = self.core(game) else { continue };
            let file = format!("{}{}", core.key, self.on.core());
            if !systems::is_free(&core.key) || *path != self.cores_in.join(&file) {
                continue;
            }
            match all.iter_mut().find(|one| one.core.file == file) {
                Some(one) if one.systems.contains(&game.system.name) => {}
                Some(one) => one.systems.push(game.system.name),
                None => all.push(CoreHere {
                    core: CoreToFetch { from: from.clone(), file, into: self.cores_in.clone() },
                    systems: vec![game.system.name],
                }),
            }
        }
        all
    }

    /// What opens RetroArch itself, where a core can be fetched.
    pub fn open(&self) -> (PathBuf, Vec<String>) {
        let menu = std::iter::once("--menu".to_string()); // (not shown)
        (self.program.clone(), self.before.iter().cloned().chain(menu).collect())
    }

    /// How long it was played, in seconds, and when last: RetroArch writes both down for
    /// each core, unless it is told not to.
    pub fn played(&self, game: &Found) -> (u64, u64) {
        let file = format!("{}.lrtl", stem(&game.path)); // (not shown)
        let mut names: Vec<&str> = self
            .cores
            .iter()
            .map(|(core, _)| core)
            .filter(|core| self.is_for(core, game))
            .map(|core| core.name.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        names.iter().filter(|name| !name.is_empty()).fold((0, 0), |(played, last), name| {
            let path = self.logs.join(name).join(&file);
            let Ok(text) = std::fs::read(&path) else { return (played, last) };
            let said: serde_json::Value = serde_json::from_slice(&text).unwrap_or_default();
            // "41:05:09". (It writes the time of day it was last played too, in the time
            // zone it was in; when it wrote that is the same moment, and needs no zone.)
            let parts = said["runtime"].as_str().unwrap_or_default().split(':').map(|part| part.parse::<u64>().ok());
            let seconds = parts.collect::<Option<Vec<_>>>().filter(|parts| parts.len() == 3);
            let seconds = seconds.map_or(0, |parts| parts[0].saturating_mul(3600) + parts[1] * 60 + parts[2]);
            let written = std::fs::metadata(&path).and_then(|about| about.modified()).ok();
            let written = written.and_then(|at| at.duration_since(UNIX_EPOCH).ok()).map_or(0, |at| at.as_secs());
            (played.saturating_add(seconds), last.max(written))
        })
    }

    fn is_for(&self, core: &Core, game: &Found) -> bool {
        core.databases.iter().any(|name| name == game.system.database)
    }

    /// The picture of its box, where RetroArch has fetched it.
    pub fn picture(&self, game: &Found) -> Option<PathBuf> {
        // (What a file's name may not hold is written so there.)
        let folder = self.pictures.join(game.system.database).join("Named_Boxarts"); // (not shown)
        let written = |name: &str| -> String {
            name.chars().map(|c| if "&*/:`<>?\\|\"".contains(c) { '_' } else { c }).collect()
        };
        let file = |name: &str| folder.join(format!("{}.png", written(name))); // (not shown)
        [file(&stem(&game.path)), file(&game.name)].into_iter().find(|path| path.is_file())
    }
}
