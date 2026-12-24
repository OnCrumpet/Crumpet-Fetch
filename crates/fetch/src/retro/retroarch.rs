//! RetroArch on this device: where it is, which cores it has, and the command that
//! starts a game in it.
//!
//! RetroArch is given a core and a game (`retroarch -L core.so game`,
//! <https://docs.libretro.com/guides/cli-intro>). Which core plays what is said by the
//! notes it keeps beside its cores (`*.info`); which folders it uses, by its settings
//! (`retroarch.cfg`) where they say, else as its own code has them
//! (`frontend/drivers/platform_unix.c`). All of it is only read, never written.
//!
//! [Linux only so far, from Flathub or the system's packages. Steam's own RetroArch is
//! not looked for: its guide says it cannot be handed a file with a space in its name.]

use super::{ending, stem, Found, System, ARCHIVES};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const FLATPAK: &str = "org.libretro.RetroArch"; // (not shown)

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
fn settings(text: &str) -> HashMap<String, String> {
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
}

/// Why a game cannot be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoCore {
    pub system: &'static System,
    /// What the core to get is listed as in RetroArch.
    pub get: String,
    /// RetroArch can download it itself, from its menu. (Some systems switch that off
    /// and have packages for the cores.)
    pub in_retroarch: bool,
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

/// The files in a folder with this ending, without it.
fn named(folder: &Path, end: &str) -> Vec<(String, PathBuf)> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| Some((entry.file_name().to_str()?.strip_suffix(end)?.to_string(), entry.path())))
        .collect();
    found.sort();
    found
}

impl RetroArch {
    /// The RetroArch here; of two, the one that has more cores.
    pub fn find(places: &Places) -> Option<RetroArch> {
        if !cfg!(target_os = "linux") {
            return None;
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
        let mut found = Self::with(places, &base, &whole, &files, &[]);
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
        let mut found = Self::with(places, &places.config.join("retroarch"), &whole, places.root, &folders);
        found.program = program;
        found
    }

    /// `base` is its settings folder, `whole` its settings as installed for everybody,
    /// `inside` what it sees as its own files, and `more` further folders of cores.
    fn with(places: &Places, base: &Path, whole: &str, inside: &Path, more: &[PathBuf]) -> RetroArch {
        let mut said = settings(whole);
        said.extend(settings(&std::fs::read_to_string(base.join("retroarch.cfg")).unwrap_or_default()));
        let folder = |name: &str| -> Option<PathBuf> {
            let value = said.get(name).filter(|value| !matches!(value.as_str(), "" | "default"))?; // (not shown)
            Some(match value.strip_prefix("~/") {
                Some(rest) => places.home.join(rest),
                // (Flatpak shows a program its own files at `/app`.)
                None => match value.strip_prefix("/app/") {
                    Some(rest) => inside.join(rest),
                    None => PathBuf::from(value),
                },
            })
        };
        let own = |name: &str, usual: &str| folder(name).unwrap_or_else(|| base.join(usual));
        let cores = own("libretro_directory", "cores");
        let notes = [
            folder("libretro_info_path"),
            Some(places.root.join("usr/share/libretro/info")),
            Some(inside.join("share/libretro/info")),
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
        for (key, path) in std::iter::once(&cores).chain(more).flat_map(|folder| named(folder, "_libretro.so")) {
            if here.iter().all(|(core, _)| core.key != key) {
                let note = known.iter().find(|core| core.key == key).cloned();
                here.push((note.unwrap_or(Core { key, ..Core::default() }), path));
            }
        }
        RetroArch {
            program: PathBuf::new(),
            before: Vec::new(),
            cores: here,
            known,
            system: own("system_directory", "system"),
            pictures: own("thumbnails_directory", "thumbnails"),
            logs: folder("runtime_log_directory")
                .unwrap_or_else(|| own("playlist_directory", "playlists").join("logs")),
            fetches_cores: said.get("menu_show_core_updater").is_none_or(|on| on == "true"),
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
            let keys = game.system.cores;
            let first = keys.iter().find(reads).or(keys.first()).copied().unwrap_or_default();
            let noted = noted(&first).map(|core| core.title.clone());
            return Err(NoCore {
                system: game.system,
                get: noted.filter(|title| !title.is_empty()).unwrap_or_else(|| first.to_string()),
                in_retroarch: self.fetches_cores,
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
