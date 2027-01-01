//! What starts one of the person's own games, or what is missing for that.
//!
//! One question, [`Here::start`], for every client: the answer is either a program with
//! its arguments, or a [`Missing`] that says in words what is in the way and names the
//! program that Crumpet can install to put it right. Nobody is told to go and install
//! something: a client puts it on a button.
//!
//! Of several programs that would do, the person's choice counts first (kept in
//! [`Kept`], for a game or for all of a system's), then the one the game was played in
//! before, because its saves are there, then one that has all it needs, then the order of
//! [`EMULATORS`], where RetroArch comes after the programs made for one console and before
//! those that play many. A core or program whose licence is not free is started where it
//! is, and never offered.
//!
//! What was tried with the real programs is said in [`emulators`].

use super::emulators::{self, emulator, Emulator, Installed, Not, EMULATORS};
use super::kept::Kept;
use super::retroarch::{self, On, RetroArch};
use super::{Found, System};
use crate::dirs::Dirs;
use crate::model::{AppId, SourceKind};
use std::path::{Path, PathBuf};

/// RetroArch's id among the programs to choose from.
pub const RETROARCH: &str = "retroarch";

/// The first of [`EMULATORS`] that comes after RetroArch.
const MANY_SYSTEMS: &str = "mgba";

/// A program that can be had for this device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Get {
    /// An id of [`EMULATORS`], or [`RETROARCH`].
    pub id: &'static str,
    pub name: &'static str,
    /// What to install.
    pub app: AppId,
}

/// What starts a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    /// The program chosen: an id of [`EMULATORS`], or [`RETROARCH`].
    pub id: &'static str,
    pub name: &'static str,
    pub program: PathBuf,
    /// Each an argument by itself.
    pub args: Vec<String>,
    /// What may be in the way all the same, in words: files from the console that the
    /// program asks for. "" where nothing is known.
    pub note: String,
}

/// Why nothing starts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    /// Nothing here plays it; `get` does. Where there is nothing to install, `known` is the
    /// name of one that would, and that Crumpet cannot install on such a device.
    Program { system: &'static System, get: Option<Get>, known: Option<&'static str> },
    /// RetroArch is here, without a core for it.
    Core {
        system: &'static System,
        /// The core's own name (`bsnes`), and what RetroArch lists it as.
        core: &'static str,
        title: String,
        /// RetroArch can fetch it from its own menu (`RetroArch::open`).
        in_retroarch: bool,
        /// A program that needs no core.
        get: Option<Get>,
    },
    /// Files the game itself is made of, by name.
    Parts(Vec<String>),
    /// It is a folder with several programs, of which the person has to choose the one
    /// that starts it (kept in [`Kept::files`]).
    Which(Vec<String>),
    /// What is here plays the system's games, but opens no such file.
    Unread { system: &'static System, ending: String },
}

impl Missing {
    /// What to install to put it right.
    pub fn get(&self) -> Option<&Get> {
        match self {
            Missing::Program { get, .. } | Missing::Core { get, .. } => get.as_ref(),
            _ => None,
        }
    }

    /// What to tell the person.
    pub fn words(&self) -> String {
        let some = |names: &[String]| {
            let more = if names.len() > 5 { "…" } else { "" };
            names.iter().take(5).cloned().collect::<Vec<_>>().join(", ") + more
        };
        match self {
            Missing::Program { system, get: Some(get), .. } => {
                format!("{} plays {} games, and is not on this device yet.", get.name, system.name)
            }
            Missing::Program { system, get: None, known: Some(known) } => format!(
                "{known} plays {} games. It is not on this device, and cannot be installed from here.",
                system.name
            ),
            Missing::Program { system, get: None, known: None } => {
                format!("No program that plays {} games is known for this device.", system.name)
            }
            Missing::Core { system, title, .. } => format!(
                "RetroArch has no core for {} games yet. A core is what plays the games of one console. The one for these is called “{title}”.",
                system.name
            ),
            Missing::Parts(names) => format!("Files of this game are missing: {}.", some(names)),
            Missing::Which(names) => format!("Several programs are in this game's folder: {}. Choose the one that starts it.", some(names)),
            Missing::Unread { system, ending } => {
                format!("No program known for {} games opens a file that ends in .{ending}.", system.name)
            }
        }
    }
}

/// A program the person can choose for a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: &'static str,
    pub name: &'static str,
    /// It is the one that starts the game as things are.
    pub now: bool,
}

/// What this device has to play with. Finding it reads folders: do it off the thread that
/// draws, and again after something was installed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Here {
    pub retroarch: Option<RetroArch>,
    pub emulators: Vec<Installed>,
    /// Of the demo: its games are no files, and what is said of them is made up too.
    made_up: bool,
}

impl Here {
    /// What is on this device.
    pub fn look(dirs: &Dirs) -> Here {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let home = var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_default(); // (not shown)
                                                                                   // (`config` is Crumpet's own folder in the person's.)
        let config = dirs.config.parent().unwrap_or(&dirs.config);
        let apps = emulators::folders_of_programs(&home, &dirs.applications);
        Here::find(&emulators::Places {
            usual: retroarch::Places {
                home: &home,
                config,
                flatpak_roots: &dirs.flatpak_roots,
                flatpak: &dirs.flatpak,
                programs: &dirs.programs,
                root: Path::new("/"),
            },
            apps: &apps,
        })
    }

    pub fn find(places: &emulators::Places) -> Here {
        Here { retroarch: RetroArch::find(&places.usual), emulators: emulators::find(places), made_up: false }
    }

    /// What the demo's made-up device has (see `demo::games`).
    pub fn demo() -> Here {
        Here { made_up: true, ..Here::default() }
    }

    /// Every way this game could be started here, the best first.
    fn ways(&self, kept: &Kept, game: &Found, whole_screen: bool) -> (Vec<Start>, Option<Not>) {
        // (On a drive that is not plugged in, or gone since the folders were read.)
        if !game.path.exists() {
            let name = game.path.file_name().unwrap_or_default().to_string_lossy().to_string();
            return (Vec::new(), Some(Not::Without(vec![name])));
        }
        let key = game.path.to_string_lossy();
        let after = EMULATORS.iter().position(|one| one.id == MANY_SYSTEMS).unwrap_or(EMULATORS.len());
        // (Of things that count alike, the order; twice, so that RetroArch fits between.)
        let mut ways: Vec<((bool, bool, usize), Start)> = Vec::new();
        let mut not = None;
        for (at, here) in self.emulators.iter().filter_map(|here| {
            let at = EMULATORS.iter().position(|one| one == here.emulator)?;
            here.emulator.plays(game.system.key).then_some((at, here))
        }) {
            let file = kept.files.get(key.as_ref()).map(String::as_str);
            match here.start(game, whole_screen, file) {
                Ok((program, args)) => {
                    let Emulator { id, name, .. } = here.emulator;
                    let asks = here.emulator.asks(game.system.key);
                    let lacks = here.lacks(game.system.key);
                    let note = match lacks {
                        Some(lacks) => format!(
                            "{name} asks for files from the console itself, which only you can add, and has none yet. It looks in {}.",
                            lacks.folder.display()
                        ),
                        None if asks && !here.is_sure() => format!(
                            "If it does not start: {name} asks for files from the console itself, which only you can add."
                        ),
                        None => String::new(),
                    };
                    ways.push(((true, !note.is_empty(), at * 2), Start { id, name, program, args, note }));
                }
                // What the game itself lacks says more than that a program is not for it.
                Err(why) if not.is_none() || why != Not::Its => not = Some(why),
                Err(_) => {}
            }
        }
        // (A folder is for RetroArch only where its core takes one, which none here does.)
        let missing = emulators::missing_parts(&game.path);
        let file = game.path.is_file() && missing.is_empty();
        if let Some(start) = self.retroarch.as_ref().filter(|_| file).and_then(|it| it.start(game, whole_screen).ok()) {
            let played = self.retroarch.as_ref().is_some_and(|it| it.played(game).0 > 0);
            let note = match start.needs.is_empty() {
                true => String::new(),
                false => format!(
                    "If it does not start: its core asks for files from the console itself, which only you can add. It looks for {} in {}.",
                    start.needs.join(", "),
                    start.folder.display()
                ),
            };
            let order = (!played, !note.is_empty(), (after * 2).saturating_sub(1));
            let retroarch::Start { program, args, .. } = start;
            ways.push((order, Start { id: RETROARCH, name: "RetroArch", program, args, note }));
        // (not shown)
        } else if !missing.is_empty() {
            not = Some(Not::Without(missing));
        }
        ways.sort_by_key(|(order, _)| *order);
        let mut ways: Vec<Start> = ways.into_iter().map(|(_, start)| start).collect();
        // The person's own choice, for the game before the system; one that is not here any
        // more, or does not open this file, leaves it to the order.
        let chosen = [game.system.key, key.as_ref()].into_iter().filter_map(|of| kept.programs.get(of));
        for id in chosen {
            if let Some(at) = ways.iter().position(|way| way.id == id) {
                let way = ways.remove(at);
                ways.insert(0, way);
            }
        }
        (ways, not)
    }

    /// What starts this game, on the whole screen where asked; else what is missing.
    pub fn start(&self, kept: &Kept, game: &Found, whole_screen: bool) -> Result<Start, Missing> {
        if self.made_up {
            return crate::demo::games::start(game, whole_screen);
        }
        self.start_on(On::here(), kept, game, whole_screen)
    }

    pub(super) fn start_on(
        &self,
        on: Option<On>,
        kept: &Kept,
        game: &Found,
        whole_screen: bool,
    ) -> Result<Start, Missing> {
        let (ways, not) = self.ways(kept, game, whole_screen);
        if let Some(first) = ways.into_iter().next() {
            return Ok(first);
        }
        match not {
            Some(Not::Without(names)) => return Err(Missing::Parts(names)),
            Some(Not::Unclear(names)) => return Err(Missing::Which(names)),
            _ => {}
        }
        let system = game.system;
        let get = on.and_then(|on| self.to_get(on, game));
        let core = self.retroarch.as_ref().filter(|_| game.path.is_file()).and_then(|it| it.start(game, false).err());
        match core.filter(|core| super::systems::is_free(core.core) && !core.core.is_empty()) {
            Some(core) => Err(Missing::Core {
                system,
                core: core.core,
                title: core.get,
                in_retroarch: core.in_retroarch,
                get: get.filter(|get| get.id != RETROARCH),
            }),
            None if get.is_some() => Err(Missing::Program { system, get, known: None }),
            None => {
                let there_are = |one: &&Emulator| on.is_some_and(|on| one.is_for(on)) && one.plays(system.key);
                let mut known = EMULATORS.iter().filter(there_are).peekable();
                let some = known.peek().is_some();
                let here = |one: &&Emulator| self.emulators.iter().any(|here| here.emulator == *one);
                match known.find(|one| one.opens(game) && !here(one)) {
                    None if some => Err(Missing::Unread { system, ending: super::ending(&game.path) }),
                    known => Err(Missing::Program { system, get, known: known.map(|one| one.name) }),
                }
            }
        }
    }

    /// The program to install for a game: one that is not here, opens such a file, and does
    /// best without anything else (a core, or files from the console).
    fn to_get(&self, on: On, game: &Found) -> Option<Get> {
        let system = game.system.key;
        let one = |emulator: &'static Emulator| {
            let here = self.emulators.iter().any(|here| here.emulator == emulator);
            let fits = emulator.plays(system) && !here && emulator.opens(game);
            let app = emulator.get_on(on).filter(|_| fits)?;
            Some((emulator.asks(system), Get { id: emulator.id, name: emulator.name, app }))
        };
        let all: Vec<(bool, Get)> = EMULATORS.iter().filter_map(one).collect();
        let app = match on {
            On::Linux => AppId::new(SourceKind::Flathub, retroarch::FLATPAK),
            On::Windows => AppId::new(SourceKind::Winget, "Libretro.RetroArch"), // (not shown)
            On::Mac => AppId::new(SourceKind::Homebrew, "retroarch"),
        };
        let retroarch = (self.retroarch.is_none() && game.path.is_file() && game.system.core_to_get().is_some())
            .then_some(Get { id: RETROARCH, name: "RetroArch", app }); // (not shown)
                                                                       // One made for that console alone is its best even where it asks for files.
        let first = all.iter().find(|(asks, get)| !asks || emulator(get.id).is_some_and(|one| !one.plays_many()));
        first.map(|(_, get)| get.clone()).or(retroarch).or_else(|| all.first().map(|(_, get)| get.clone()))
    }

    /// The programs here that could start this game, for the person to choose from: in the
    /// order Crumpet would take them, whichever is chosen, so that none moves as it is pressed.
    pub fn choices(&self, kept: &Kept, game: &Found) -> Vec<Choice> {
        let now = self.ways(kept, game, false).0.first().map(|way| way.id);
        let mut unchosen = kept.clone();
        unchosen.programs.clear();
        let ways = self.ways(&unchosen, game, false).0;
        ways.iter().map(|way| Choice { id: way.id, name: way.name, now: now == Some(way.id) }).collect()
    }
}

#[cfg(test)]
mod tests;
