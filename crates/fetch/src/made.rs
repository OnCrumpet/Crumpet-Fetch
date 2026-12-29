//! What an installed game is made with and what it brings along, by the names of its files.
//!
//! A game made with Unity has a `UnityPlayer.dll`, one that can use NVIDIA's DLSS has an
//! `nvngx_dlss.dll`. SteamDB keeps rules for a few hundred such things, which it reads
//! over the file lists of every game at Steam; the same rules are read here over the
//! folder of a game that is on the device ([`of_folder`]). Only names are looked at,
//! never what is in a file, and nothing is asked of anybody.
//!
//! What it says is "its files hold this", and no more:
//! - Rules are guesses, SteamDB says so itself, and one game can match several engines (a
//!   launcher or an editor made with another one). All are given.
//! - That a game's files hold DLSS does not say that the game has a setting for it, nor
//!   that this device can use it.
//! - That they hold an anti-cheat does not say whether the game can be played here:
//!   [`crate::anticheat`] and the stores' own words do.
//! - What is not found may be there all the same. Never show "no anti-cheat" from this.
//!
//! The rules are in `data/made-rules.ini`, SteamDB's file as it is at one commit
//! (`scripts/made_with.py` renews it), and are read as SteamDB's own program reads them
//! (`tests/FileDetector.php` beside the rules), second pass and all: SteamDB's own test
//! cases are among the tests here. Left out: nothing. Every pattern can be used, once
//! what only PCRE writes is written another way (see `plain`).

use regex::{Regex, RegexBuilder, RegexSet, RegexSetBuilder};
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const RULES: &str = include_str!("../data/made-rules.ini");
const NAMES: &str = include_str!("../data/made-names.txt");

/// What a part of a game is for. The first three are what matters to somebody who plays;
/// the rest is for those who ask for it ([`Kind::is_technical`]). In the order to show them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// What the game is made with: Unity, Unreal Engine, Godot.
    Engine,
    /// Draws a smaller picture and enlarges it, or puts pictures in between: DLSS, FSR, XeSS.
    Upscaling,
    /// Watches for cheating.
    AntiCheat,
    /// Another shop's or maker's launcher, which the game may set up or start first.
    Launcher,
    /// Runs an old game made for another system: DOSBox, ScummVM.
    Emulator,
    /// Plays sound or video, or carries voices.
    SoundAndVideo,
    /// Everything else a game is built from.
    Other,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Engine,
        Kind::Upscaling,
        Kind::AntiCheat,
        Kind::Launcher,
        Kind::Emulator,
        Kind::SoundAndVideo,
        Kind::Other,
    ];

    /// To be shown only where somebody asks for the technical side.
    pub fn is_technical(self) -> bool {
        !matches!(self, Kind::Engine | Kind::Upscaling | Kind::AntiCheat)
    }

    /// The words over the group.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Engine => "Game engine",
            Kind::Upscaling => "Upscaling and frame generation",
            Kind::AntiCheat => "Anti-cheat",
            Kind::Launcher => "Launcher",
            Kind::Emulator => "Emulator",
            Kind::SoundAndVideo => "Sound and video",
            Kind::Other => "Other parts",
        }
    }

    fn of(id: &str) -> Kind {
        let (section, name) = id.split_once('.').unwrap_or((id, ""));
        match section {
            "Engine" => Kind::Engine,
            "AntiCheat" => Kind::AntiCheat,
            "Launcher" => Kind::Launcher,
            "Emulator" => Kind::Emulator,
            _ if UPSCALING.contains(&name) => Kind::Upscaling,
            _ if SOUND_AND_VIDEO.contains(&name) => Kind::SoundAndVideo,
            _ => Kind::Other,
        }
    }
}

/// Of SteamDB's SDKs, those that are nothing but upscaling or frame generation. Not among
/// them: `AMD_FidelityFX_SDK`, `AMD_FSR_SDK` and `NVIDIA_Streamline`, which carry other
/// things as well, so that their files alone do not say that it is this.
const UPSCALING: &[&str] = &[
    "AMD_FidelityFX_FSR2",
    "AMD_FSR_FrameGen",
    "AMD_FSR_Upscaling",
    "Intel_XeSS",
    "NVIDIA_DLSS",
    "NVIDIA_DLSS_FrameGen",
]; // (not shown)

const SOUND_AND_VIDEO: &[&str] = &[
    "AMD_TrueAudio_Next",
    "Azure_Playfab_Party",
    "BASS",
    "Bink_Video",
    "CRIWARE",
    "Dissonance",
    "FluidSynth",
    "FMOD",
    "irrKlang",
    "iZotope",
    "Miles_Sound_System",
    "ODIN",
    "Ogg",
    "OpenAL",
    "Opus",
    "Resonance_Audio",
    "Smacker_Video",
    "Squall",
    "Steam_Audio",
    "TeamSpeak",
    "Tencent_GME",
    "Vivox",
    "Vorbis",
    "Wwise",
    "XAudio2",
]; // (not shown)

/// One thing a game's files hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Part {
    pub kind: Kind,
    /// As people know it: "NVIDIA DLSS". A name, the same in every language.
    pub name: &'static str,
    /// As SteamDB's rules call it: "SDK.NVIDIA_DLSS".
    pub id: &'static str,
    /// No one file says it: it is concluded from several that go together (GameMaker's
    /// `options.ini` and `data.win`), which is less sure.
    pub deduced: bool,
}

/// What a game's files hold: by kind, then by name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Made {
    pub parts: Vec<Part>,
    /// Every file's name was looked at. False where the folder is not there or cannot be
    /// read, or was too big to go through to its end: there may be more than was found.
    pub whole: bool,
}

impl Made {
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// The names of the parts of one kind.
    pub fn named(&self, kind: Kind) -> Vec<&'static str> {
        self.parts.iter().filter(|part| part.kind == kind).map(|part| part.name).collect()
    }

    /// The kinds there is something of, in the order to show them, with the names.
    pub fn groups(&self) -> Vec<(Kind, Vec<&'static str>)> {
        Kind::ALL.iter().map(|kind| (*kind, self.named(*kind))).filter(|(_, names)| !names.is_empty()).collect()
    }
}

/// What the game with these files holds: every file it has, by its path from the game's
/// folder, with `/` between folders ("Tide_Data/Plugins/fmod.dll").
pub fn detect<'a>(files: impl Iterator<Item = &'a str>) -> Made {
    let mut seen = Seen::default();
    files.for_each(|file| seen.look(file));
    seen.made(true)
}

/// How far a game's folder is gone through. Folders nearest the top come first, where
/// what tells most is, so that a game too big for this is still mostly known.
#[derive(Clone, Copy)]
struct Limits {
    depth: usize,
    folders: usize,
    files: usize,
    time: Duration,
}

const LIMITS: Limits = Limits { depth: 32, folders: 20_000, files: 200_000, time: Duration::from_secs(5) };

/// What the game installed in this folder holds. Reads the names in it from the disk, for
/// some seconds at most: not on the thread that draws. The folder is the game's own (see
/// `source::steam::installed_folder`), since some rules go by where in it a file is.
///
/// Links are names like any other (`libfmod.so`) and are never followed. The Windows a
/// game may have been set up in (`drive_c/windows`) is left out: it is not the game's.
pub fn of_folder(path: &Path) -> Made {
    within(path, LIMITS)
}

fn within(path: &Path, limits: Limits) -> Made {
    let started = Instant::now();
    let mut seen = Seen::default();
    let mut whole = true;
    let (mut folders, mut files) = (0, 0);
    // Each with its path from the game's folder, which ends in `/` (or is empty).
    let mut waiting = VecDeque::from([(path.to_path_buf(), String::new(), 0)]);
    'all: while let Some((folder, within, depth)) = waiting.pop_front() {
        folders += 1;
        if folders > limits.folders {
            whole = false;
            break;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            whole = false;
            continue;
        };
        for entry in entries {
            if files >= limits.files || started.elapsed() > limits.time {
                whole = false;
                break 'all;
            }
            let Ok(entry) = entry else {
                whole = false;
                continue;
            };
            let name = entry.file_name();
            let named = format!("{within}{}", name.to_string_lossy());
            // Of the entry itself, not of what a link leads to.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if name == "windows" && (within == "drive_c/" || within.ends_with("/drive_c/")) {
                    continue;
                }
                if depth >= limits.depth {
                    whole = false;
                    continue;
                }
                waiting.push_back((entry.path(), named + "/", depth + 1));
            } else {
                files += 1;
                seen.look(&named);
            }
        }
    }
    seen.made(whole)
}

/// One pattern of SteamDB's, and what it says a file is.
struct Rule {
    /// The section and the name: "Engine.Unity".
    id: &'static str,
    pattern: String,
    /// A file is only one thing of those that one of SteamDB's joined patterns looks for:
    /// the patterns of a section that begin alike, for one ending or for any.
    joined: (&'static str, bool, bool),
    /// Which of them is tried first: the longest as written there, with its number.
    weight: usize,
    /// Made when two match one file, which is seldom.
    alone: OnceLock<Option<Regex>>,
}

struct Rules {
    rules: Vec<Rule>,
    set: RegexSet,
}

/// Any folder's or file's name from its start, as most of the patterns begin.
const PREFIX: &str = "(?:^|/)";

fn rules() -> &'static Rules {
    static ALL: OnceLock<Rules> = OnceLock::new();
    ALL.get_or_init(|| compiled(RULES))
}

fn compiled(text: &'static str) -> Rules {
    let rules = parse(text);
    // (That it compiles is a test's to say; it is in the crate and cannot change.)
    let set = RegexSetBuilder::new(rules.iter().map(|rule| &rule.pattern))
        .case_insensitive(true)
        .unicode(false)
        .size_limit(64 << 20)
        // Several hundred patterns at once: with the usual two megabytes it runs out,
        // starts anew over and over, and takes forty times as long (see `how_long`).
        .dfa_size_limit(16 << 20)
        .build()
        .unwrap_or_else(|_| RegexSet::empty());
    Rules { rules, set }
}

/// The lines of a file like SteamDB's: the section each is in, its name and its value.
fn lines(text: &'static str) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let mut section = "";
    text.lines().filter_map(move |line| {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            section = name;
            return None;
        }
        if line.is_empty() || line.starts_with([';', '#']) {
            return None;
        }
        let (name, value) = line.split_once('=')?;
        // What comes after a semicolon is a remark, as PHP reads such a file.
        let value = value.split(';').next().unwrap_or_default();
        Some((section, name.trim().trim_end_matches("[]"), value.trim()))
    })
}

fn parse(text: &'static str) -> Vec<Rule> {
    // The names people use are known for every rule; its id is that list's, so that
    // nothing has to be put together to stand for as long as the program runs.
    let ids: HashMap<&'static str, &'static str> = names().keys().map(|id| (*id, *id)).collect();
    lines(text)
        .enumerate()
        .filter_map(|(number, (section, name, value))| {
            let full = format!("{section}.{name}");
            // What only counts together with others (see `deduced`) has no name.
            let id = match section {
                "Evidence" => name,
                _ => ids.get(full.as_str()).copied()?,
            };
            let (begins, written) = match value.strip_prefix(PREFIX) {
                Some(rest) => (true, rest),
                None => (false, value),
            };
            Some(Rule {
                id,
                pattern: plain(value),
                joined: (section, begins, one_ending(value)),
                // SteamDB puts "(*:12)", a pattern's number, behind each.
                weight: written.len() + number.to_string().len(),
                alone: OnceLock::new(),
            })
        })
        .collect()
}

/// Does it ask for an ending, or one of several (`\.dll$`, `\.(?:dll|so)$`)? SteamDB joins
/// those by ending, apart from the others.
fn one_ending(pattern: &str) -> bool {
    let Some((_, ending)) = pattern.strip_suffix('$').and_then(|rest| rest.rsplit_once(r"\.")) else { return false };
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    match ending.strip_prefix("(?:").and_then(|rest| rest.strip_suffix(')')) {
        Some(several) => !several.is_empty() && several.chars().all(|c| word(c) || c == '|'),
        None => !ending.is_empty() && ending.chars().all(word),
    }
}

/// The pattern without what only PCRE knows: `(?>a|b)` and `a++`, which tell it not to
/// come back and try less. They are there to save time, which this library needs no help
/// with. They could change what matches only where the text after could match what was
/// taken before (`\w++` with a letter behind it), or a longer choice stood behind its own
/// beginning; none of SteamDB's does, and its test cases say so of new ones.
fn plain(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let (mut escaped, mut quantified) = (false, false);
    for c in pattern.replace("(?>", "(?:").chars() {
        if c == '+' && quantified {
            quantified = false;
            continue;
        }
        // (The `?` of `(?:` is no quantifier, and no `+` can follow it.)
        quantified = !escaped && matches!(c, '+' | '*' | '?' | '}');
        escaped = c == '\\' && !escaped;
        out.push(c);
    }
    out
}

/// Every id, and what people call it.
fn names() -> &'static HashMap<&'static str, &'static str> {
    static NAMED: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    NAMED.get_or_init(|| lines(NAMES).map(|(_, id, name)| (id, name)).collect())
}

impl Rules {
    /// What this file says, at most one thing for each of SteamDB's joined patterns: the
    /// one that begins to match first, and of those the one tried first.
    fn of(&self, file: &str, found: &mut dyn FnMut(&Rule)) {
        let matched: Vec<&Rule> = self.set.matches(file).iter().map(|at| &self.rules[at]).collect();
        for (at, rule) in matched.iter().enumerate() {
            let rivals = || matched.iter().enumerate().filter(|(_, other)| other.joined == rule.joined);
            let first = rivals().count() == 1
                || rivals()
                    .min_by_key(|(at, other)| (other.starts(file), std::cmp::Reverse(other.weight), *at))
                    .is_some_and(|(best, _)| best == at);
            if first {
                found(rule);
            }
        }
    }
}

impl Rule {
    /// Where in the file's path it begins to match.
    fn starts(&self, file: &str) -> usize {
        let alone = self
            .alone
            .get_or_init(|| RegexBuilder::new(&self.pattern).case_insensitive(true).unicode(false).build().ok());
        alone.as_ref().and_then(|pattern| pattern.find(file)).map_or(usize::MAX, |found| found.start())
    }
}

/// What the files looked at so far say.
#[derive(Default)]
struct Seen {
    /// The ids of rules, and the bare names of evidence.
    found: HashSet<&'static str>,
    /// For Godot (see `godot`), in capitals: the packs, and the pack each program would have.
    packs: Vec<String>,
    programs: HashSet<String>,
}

impl Seen {
    fn look(&mut self, file: &str) {
        rules().of(file, &mut |rule| {
            self.found.insert(rule.id);
        });
        let file = file.to_ascii_uppercase();
        let (folder, name) = file.rsplit_once('/').unwrap_or(("", &file));
        if name.is_empty() {
            return; // no file
        }
        match name.rsplit_once('.').map(|(_, ending)| ending) {
            Some("PCK") => self.packs.push(file),
            Some(ending @ ("EXE" | "X86" | "X86_32" | "X86_64")) => {
                let pack = format!("{}PCK", &file[..file.len() - ending.len()]); // (not shown)
                self.programs.insert(pack);
            }
            // A program on macOS or Linux may have no ending. On macOS its pack is in the
            // folder beside its own.
            None if folder.ends_with("/MACOS") => {
                self.programs.insert(format!("{}.PCK", file.replace("/MACOS/", "/RESOURCES/")));
            }
            None => {
                self.programs.insert(file + ".PCK");
            }
            _ => {}
        }
    }

    /// Is it Godot's pack? Each program has one of its own name, or the only packs there
    /// are are called `data.pck`. (Other engines have files ending in `.pck` too.)
    fn godot(&self) -> bool {
        let only_data = self.packs.iter().all(|pack| pack.rsplit('/').next() == Some("DATA.PCK"));
        !self.packs.is_empty() && (only_data || self.packs.iter().any(|pack| self.programs.contains(pack)))
    }

    fn made(mut self, whole: bool) -> Made {
        // Some of it goes by what is not there, which only a look at everything tells.
        let deduced = whole.then(|| deduced(&|id| self.found.contains(id), self.godot())).flatten();
        let deduced = deduced.filter(|id| self.found.insert(id));
        let mut parts: Vec<Part> = self
            .found
            .iter()
            .filter_map(|id| {
                let (id, name) = names().get_key_value(id)?;
                Some(Part { kind: Kind::of(id), name, id, deduced: deduced == Some(*id) })
            })
            .collect();
        parts.sort_by_cached_key(|part| (part.kind, part.name.to_lowercase(), part.id));
        Made { parts, whole }
    }
}

/// The engine that several files together speak for, where none does alone. SteamDB's
/// `TryDeduceEngine`, in its order; like there, also where an engine was found already
/// (a game made with Heaps shows its HashLink first).
fn deduced(has: &dyn Fn(&str) -> bool, godot: bool) -> Option<&'static str> {
    let dos = has("Emulator.DOSBOX");
    let count = |ids: &[&str]| ids.iter().filter(|id| has(id)).count();
    if has("ARC") && has("TAB") {
        Some("Engine.ApexEngine")
    } else if has("RPF") && has("METADATA_DAT") {
        Some("Engine.RAGE")
    } else if has("HDLL") && !has("Engine.Lime_OR_OpenFL") {
        Some("Engine.Heaps")
    } else if dos && has("Build") {
        Some("Engine.Build")
    } else if dos && (has("VSWAP") || (has("CFG") && has("WAD"))) {
        Some("Engine.idTech")
    } else if has("U") && !dos {
        // Only the first id Tech and Unreal have files ending in `.u`.
        Some("Engine.Unreal")
    } else if has("BIF") && has("TLK") {
        // BioWare's. Aurora has these two besides, Infinity has not.
        Some(if has("RIM") || has("TGA") { "Engine.Aurora" } else { "Engine.Infinity" })
    } else if count(&["OPTIONS_INI", "DATA_WIN", "SND_OGG"]) > 1 {
        Some("Engine.GameMaker")
    } else if has("SIERRA_EXE") && has("SCR") {
        Some("Engine.SCI")
    } else if godot {
        Some("Engine.Godot")
    } else {
        has("PK3").then_some("Engine.idTech")
    }
}

#[cfg(test)]
mod tests;
