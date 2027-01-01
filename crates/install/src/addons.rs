//! Putting community add-ons into a game, and taking them out again.
//!
//! Finding hands over a [`Package`]: a zip file from a site where anybody can publish one,
//! and which game it is for. Here that game is found on the device ([`find_game`]), the
//! file is fetched and checked ([`install`]), and what was put there is written down, so
//! that it can be replaced by a newer version or taken away ([`remove`]), and nothing else
//! with it.
//!
//! - **World of Warcraft:** the file's folders go into `Interface/AddOns` of each version of
//!   the game that the package is for and that is here. They hold Lua, words, pictures and
//!   sounds, which only the game reads; a file with a program in it is refused.
//! - **Games made with Unity**, from Steam: through the loader BepInEx, which goes into the
//!   game's folder, and plug-ins for it, which go below `BepInEx`. Those are programs, run
//!   by the game with all that it may do. Nothing here can tell a good one from a bad one:
//!   that is for whoever offers them to say.
//! - **Balatro**, from Steam: mods are Lua, pictures and sounds, each in a folder of its own
//!   where the game keeps what it saves (`Balatro/Mods`). The loader Lovely, a library, goes
//!   into the game's folder. A mod's code runs in the game with all that it may do.
//! - **Hollow Knight**, from Steam: mods are libraries, below the game's own. What loads them,
//!   the Modding API, takes the place of the game's own code. The files it replaces are kept in
//!   the game's folder and moved back when it is taken out. Where Steam has put newer ones
//!   there since, those stay.
//! - **Kerbal Space Program**, from Steam: mods go into `GameData` and `Ships`, by rules that
//!   the list of mods has for each. They hold libraries, which the game loads by itself.
//! - **Luanti**, from anywhere: games, mods and texture packs, each in a folder of its own
//!   where Luanti keeps what is the person's. They are Lua, which Luanti
//!   keeps from the rest of the device unless the person allows more.
//!
//! What holds for all:
//!
//! - All of the file is checked before the game is touched (see `unpack`). It is unpacked
//!   beside the game's own folders, on the same disk, and moved into place file by file.
//!   What is to be moved is written down first. If a move fails, all of them are taken back;
//!   if the power goes, the next use of this module takes them back.
//! - Nothing the person or another program put there is written over. Where an add-on that
//!   is not in the record stands in the way, the install stops and says so
//!   (`told::Action::TakeOver`); told to go on, it moves the old one into a folder of
//!   Crumpet's. Settings (`BepInEx/config`) are only put where there are none, and World of
//!   Warcraft's (`WTF`) are never touched.
//! - Links are not followed: a folder of the game's that is a link to somewhere else is
//!   left alone, and said.
//! - Nothing from an add-on is run.
//!
//! ```text
//! <settings>/addons.json                 what was put where, and the folders the person chose
//! <settings>/addons-replaced/<day>-<…>/  what an add-on took the place of
//! <game>/.crumpet-addon-<…>/             while one is being put in, and no longer
//! <game>/.crumpet-originals/             files of the game's own that an add-on replaced
//! ```
//!
//! \[Tried only with made-up games and files, on Linux. Not with World of Warcraft or a game
//! that loads BepInEx, nor on Windows or a Mac.\]

mod games;
mod unpack;

pub use games::{find_game, games_here, is_here, Build, Game, GameFolder};

use crate::install::{journal, sha256_of, Dirs};
use crumpet_fetch::addons::{Package, Place, Warcraft, BALATRO, HOLLOW_KNIGHT, KERBAL};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::library::{now_unix, write_private};
use crumpet_fetch::model::AppId;
use crumpet_fetch::platform::Os;
use crumpet_fetch::told::{Action, Told};
use crumpet_fetch::turn::Turn;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// One file that was put into a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Put {
    /// From the game's folder (or [`Installed::outside`]), with `/` between folders.
    pub path: String,
    pub size: u64,
    pub sha256: String,
    /// Settings: the game and the person change them, and they are left as they are.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settings: bool,
}

/// An add-on that Crumpet put into a game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Installed {
    /// The add-on's id, as `AppId` writes it.
    pub id: String,
    pub name: String,
    pub version: String,
    /// The game's folder.
    pub game: PathBuf,
    /// The folder its files are in, where that is not the game's own (see
    /// [`GameFolder::mods`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside: Option<PathBuf>,
    /// The game's number at Steam; 0 for World of Warcraft and Luanti.
    pub steam: u64,
    /// The versions of World of Warcraft it is in, by their folders (`_retail_`).
    pub versions: Vec<String>,
    pub files: Vec<Put>,
    /// Which of them took the place of a file of the game's own, which is kept and is put
    /// back when the add-on is taken out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub originals: Vec<String>,
    /// The folders that were made for it, from the game's folder.
    pub folders: Vec<String>,
    pub installed_at: u64,
    /// What to set as the game's launch options in Steam, without which its add-ons are
    /// not loaded. For the person to do: Steam's settings are not changed from here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_launch_option: Option<String>,
    /// Where what it took the place of is kept, the first time and with each new version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced: Option<PathBuf>,
    /// The ids of what it does not work without: where another did as well when it was put in,
    /// of that one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// Nobody asked for it: it came with another that needs it, and goes with the last one
    /// that does (see [`crate::community`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub brought: bool,
}

impl Installed {
    /// The folder that its files' paths begin at.
    fn root(&self) -> &Path {
        self.outside.as_deref().unwrap_or(&self.game)
    }

    /// What the person does to have the add-on in their game. World of Warcraft may be
    /// open while one is put in; it reads its add-ons again when told to.
    pub fn next_step(&self) -> &'static str {
        let is_in = |folder: &str| self.files.first().is_some_and(|put| in_folder(&put.path, folder));
        match self.steam {
            // (World of Warcraft has its add-ons in one of its versions.)
            0 if self.versions.is_empty() && is_in("games") => {
                "Start Luanti again if it is open. Then choose the game there, and make a world to play it in."
            }
            0 if self.versions.is_empty() && is_in("textures") => {
                "Start Luanti again if it is open. Then turn the texture pack on in its list of content."
            }
            0 if self.versions.is_empty() => {
                "Start Luanti again if it is open. Then choose a world there, and turn the mod on for it."
            }
            0 => "If the game is open, type /reload in its chat. If the add-on isn't there then, close the game and start it again.",
            _ => "It is loaded the next time the game starts.",
        }
    }
}

/// What [`remove`] left.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Removed {
    /// Settings that were changed since, which stay for another time.
    pub left: Vec<PathBuf>,
    /// Where the add-on's files that were changed since are kept.
    pub kept: Option<PathBuf>,
}

/// One change to a game's folder that is under way: what is moved, from and to, both from
/// the game's folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Doing {
    game: PathBuf,
    /// The folder it is done in, in the game's.
    staging: String,
    moves: Vec<(String, String)>,
    /// The folders it makes in the game's.
    folders: Vec<String>,
    /// What it puts into the game's own places, as that is before it is moved there: new files,
    /// and those of the game's that go back. (An older version of Crumpet wrote down only the
    /// new ones, or none.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    new: Vec<Put>,
}

impl Doing {
    /// Take back every move that was made, the last one first. False where something could
    /// not be put back: what was there is then still in the staging folder, which stays.
    ///
    /// Somebody may have put another there since, as Steam does when it checks the game's
    /// files or updates them: that one stays, also where what
    /// was put there by this change was already, and what was there before goes to the folder for
    /// what was replaced.
    fn undo(&self, dirs: &Dirs) -> bool {
        let there = |path: &Path| std::fs::symlink_metadata(path).is_ok();
        let aside = Aside::new(dirs, &self.game.file_name().unwrap_or_default().to_string_lossy());
        let new: HashMap<&str, &Put> = self.new.iter().map(|put| (put.path.as_str(), put)).collect();
        let mut whole = true;
        for (place, to) in self.moves.iter().rev() {
            let is_now = new.get(to.as_str()).map_or(Ok(Now::AsPut), |put| now(&self.game, put));
            let old = to.starts_with(&self.staging) || to.starts_with(ORIGINALS);
            let (from, to) = (self.game.join(place), self.game.join(to));
            if old && there(&from) {
                // (Folders that were made for the add-on are where the old one was.)
                still_used(&self.game, &self.folders);
            }
            match (there(&from), there(&to)) {
                (false, true) if is_now.is_err() => whole = false,
                (false, true) if !matches!(is_now, Ok(Now::AsPut)) => {}
                (false, true) => {
                    let made = from.parent().map_or(Ok(()), std::fs::create_dir_all);
                    if made.and_then(|()| std::fs::rename(&to, &from)).is_err() {
                        whole = false;
                    }
                }
                // (Where something of the new add-on could not be taken out, that may be what
                // stands there: all waits for the next time.)
                (true, true) if old && whole => whole = move_aside(&to, &aside.folder.join(place)).is_ok(),
                _ => {}
            }
        }
        still_used(&self.game, &self.folders);
        whole
    }
}

/// Files that are to be moved into the game's own places, as they are now where they are moved
/// from. Without those with a name that [`now`] does not look at.
fn as_they_are<'a>(root: &Path, moves: impl IntoIterator<Item = &'a (String, String)>) -> Result<Vec<Put>> {
    let as_it_is = |(from, to): &(String, String)| -> Result<Put> {
        let from = root.join(from);
        let size = std::fs::metadata(&from)?.len();
        Ok(Put { path: to.clone(), size, sha256: sha256_of(&from)?, settings: false })
    };
    moves.into_iter().filter(|(_, to)| plain(to)).map(as_it_is).collect()
}

/// What is kept, in one file, so that one writing of it is what makes a change count.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    installed: Vec<Installed>,
    /// Where the person said World of Warcraft is.
    folders: Vec<PathBuf>,
    /// Changes that were begun and have not ended.
    doing: Vec<Doing>,
    /// Staging folders whose work is done, or never began: to be deleted.
    spent: Vec<PathBuf>,
    /// What the person was asked about last.
    #[serde(skip_serializing_if = "Option::is_none")]
    asked: Option<Asked>,
}

/// What stands where an add-on goes, and was not put there by Crumpet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct InTheWay {
    /// The add-on it is in the way of.
    id: String,
    /// The folder that the paths begin at.
    root: PathBuf,
    paths: Vec<String>,
    /// What the person is told that each is called.
    names: Vec<String>,
}

/// A question whether what is in the way may be replaced: exactly what it was about, since
/// its words name only some of many, and a yes to it is a yes to nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Asked {
    text: String,
    about: Vec<InTheWay>,
}

impl Asked {
    fn about(about: Vec<InTheWay>) -> Asked {
        let names: Vec<&str> = about.iter().flat_map(|one| &one.names).map(String::as_str).collect();
        Asked { text: named(&names), about }
    }

    fn told(&self) -> Error {
        let name = &self.text;
        let mut paths = self.about.iter().flat_map(|one| one.paths.iter().map(|path| one.root.join(path)));
        let first = paths.next().unwrap_or_default();
        let several = paths.next().is_some();
        let summary = match several {
            false => format!("{name} is already in the game, and something else put it there."),
            true => format!("{name} are already in the game, and something else put them there."),
        };
        let detail = match several {
            false => format!(
                "It is in {}. It can be replaced: the one there now is then moved to a folder of Crumpet's, not deleted.",
                first.display()
            ),
            true => format!(
                "The first is in {}. They can be replaced: those there now are then moved to a folder of Crumpet's, not deleted.",
                first.display()
            ),
        };
        Told::new(summary).detail(detail).action(Action::TakeOver(self.text.clone())).into()
    }
}

/// What the person said yes to (the text of a `told::Action::TakeOver`), and what stood in
/// the way of the add-ons that were put in with it so far.
pub(crate) struct Yes<'a> {
    to: Option<&'a str>,
    met: Vec<InTheWay>,
}

impl<'a> Yes<'a> {
    pub(crate) fn to(to: Option<&'a str>) -> Yes<'a> {
        Yes { to, met: Vec::new() }
    }

    /// Go on where the person was told of exactly this, and ask them otherwise. The question
    /// names what they said yes to before as well: by the time it is answered, that is back in
    /// its place, and is to be replaced with the same yes.
    fn is_for(&mut self, dirs: &Dirs, kept: &mut Kept, this: InTheWay) -> Result<()> {
        let said = kept.asked.as_ref().filter(|asked| self.to == Some(asked.text.as_str()));
        let told_of = said.is_some_and(|asked| asked.about.contains(&this));
        self.met.push(this);
        if told_of {
            return Ok(());
        }
        let asked = Asked::about(self.met.clone());
        let told = asked.told();
        kept.asked = Some(asked);
        kept.save(dirs)?;
        Err(told)
    }
}

/// These, as they are named in a sentence: three of them at the most.
pub(crate) fn named(names: &[impl AsRef<str>]) -> String {
    let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
    match names[..] {
        [] => String::new(),
        [one] => one.to_string(),
        [one, two] => format!("{one} and {two}"),
        [one, two, three] => format!("{one}, {two} and {three}"),
        [one, two, three, ..] => format!("{one}, {two}, {three} and {} more", names.len() - 3),
    }
}

const STAGING: &str = ".crumpet-addon-"; // (not shown)
/// Where files of a game's own are kept while an add-on is in their place.
const ORIGINALS: &str = ".crumpet-originals"; // (not shown)

impl Kept {
    fn file(dirs: &Dirs) -> PathBuf {
        dirs.config.join("addons.json")
    }

    /// As it was last written. One that cannot be read is an error, never an empty list:
    /// saved over, nobody would know any more what in the games is Crumpet's.
    fn open(dirs: &Dirs) -> Result<Kept> {
        let text = match std::fs::read(Kept::file(dirs)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Kept::default()),
            Err(e) => return Err(e.into()),
        };
        serde_json::from_slice(&text).map_err(|e| {
            let file = Kept::file(dirs);
            Told::new("The list of your add-ons can't be read, so nothing was changed.")
                .detail(format!("The file {} is damaged ({e}).", file.display()))
                .into()
        })
    }

    fn save(&self, dirs: &Dirs) -> Result<()> {
        write_private(&Kept::file(dirs), &serde_json::to_vec(self)?)
    }

    /// Put right what was cut off half way, by the power or by the app being closed. What is
    /// on a disk that is not here now waits for it.
    fn mend(&mut self, dirs: &Dirs) -> Result<()> {
        if self.doing.is_empty() && self.spent.is_empty() {
            return Ok(());
        }
        let before = self.clone();
        for doing in std::mem::take(&mut self.doing) {
            let named = doing.staging.starts_with(STAGING) && !doing.staging.contains(['/', '\\']);
            if doing.game.is_dir() && named && doing.undo(dirs) {
                self.spent.push(doing.game.join(&doing.staging));
            } else {
                self.doing.push(doing);
            }
        }
        // (Still needed by a change that could not be taken back.)
        let needed: Vec<PathBuf> = self.doing.iter().map(|doing| doing.game.join(&doing.staging)).collect();
        self.spent.retain(|folder| !needed.contains(folder) && !sweep(folder));
        match *self == before {
            true => Ok(()),
            false => self.save(dirs),
        }
    }
}

/// Delete a staging folder. True once it is gone; false also where its disk is.
fn sweep(folder: &Path) -> bool {
    let ours = folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with(STAGING));
    if !ours || !folder.parent().is_some_and(Path::is_dir) {
        return !ours;
    }
    let _ = std::fs::remove_dir_all(folder);
    std::fs::symlink_metadata(folder).is_err()
}

fn new_name() -> String {
    let mut random = [0u8; 8];
    // (Where the system has none to give, the clock and the process tell two apart.)
    if getrandom::fill(&mut random).is_err() {
        random = (now_unix() << 24 ^ u64::from(std::process::id())).to_le_bytes();
    }
    crumpet_fetch::http::hex(&random)
}

/// The versions of the game, by the names of their folders.
fn folders_of(versions: &[Warcraft]) -> Vec<String> {
    versions.iter().map(|version| version.folder().to_string()).collect()
}

/// Are these the same folder, however each is written?
fn same_folder(a: &Path, b: &Path) -> bool {
    a == b || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// The way to `path` in the game's folder, spelled as it is on the disk: Windows and macOS
/// do not tell capitals apart, and in a game's folder on Linux that Wine runs, `addons`
/// beside `AddOns` would be another folder that the game may or may not read.
fn as_spelled(game: &Path, path: &str) -> String {
    let mut folder = game.to_path_buf();
    let mut spelled: Vec<String> = Vec::new();
    for part in path.split('/') {
        let name = match std::fs::symlink_metadata(folder.join(part)) {
            Ok(_) if cfg!(target_os = "linux") => part.to_string(),
            _ => {
                let names = std::fs::read_dir(&folder).into_iter().flatten().flatten();
                let mut names = names.filter_map(|entry| entry.file_name().into_string().ok());
                names.find(|name| name.to_lowercase() == part.to_lowercase()).unwrap_or(part.to_string())
            }
        };
        folder.push(&name);
        spelled.push(name);
    }
    spelled.join("/")
}

/// Is every folder on the way to `path` one of the game's own, or not there yet? A link
/// (on Windows also a junction) leads somewhere that is not the game's.
fn stays_in(game: &Path, path: &str) -> bool {
    let mut folder = game.to_path_buf();
    let folders = path.rsplit_once('/').map_or("", |(folders, _)| folders);
    folders.split('/').filter(|part| !part.is_empty()).all(|part| {
        folder.push(part);
        match std::fs::symlink_metadata(&folder) {
            Ok(there) => there.is_dir(),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        }
    })
}

fn led_away(path: &Path) -> Error {
    Told::new("A folder of the game leads somewhere else, so nothing was changed.")
        .detail(format!(
            "Something on the way to {} is a link. Add-ons are only put into the game's own folder.",
            path.display()
        ))
        .into()
}

/// How a file that was put there is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now {
    AsPut,
    Changed,
    /// Gone, or something else stands there (a folder, a link): none of Crumpet's.
    Gone,
}

fn now(game: &Path, put: &Put) -> Result<Now> {
    let path = game.join(&put.path);
    if !plain(&put.path) || !stays_in(game, &put.path) {
        return Ok(Now::Gone);
    }
    match std::fs::symlink_metadata(&path) {
        Ok(there) if there.is_file() => {
            let same = there.len() == put.size && sha256_of(&path)? == put.sha256;
            Ok(if same { Now::AsPut } else { Now::Changed })
        }
        _ => Ok(Now::Gone),
    }
}

/// Is this a path of plain names? What the record says is checked as an add-on's names are:
/// a file on the disk can be changed by others.
fn plain(path: &str) -> bool {
    path.split('/').all(|part| unpack::wrong_with(part).is_none())
}

/// Copy a file or a folder with all in it to where Crumpet keeps what was replaced. A link
/// in it is refused: what it leads to is not here to be kept.
fn copy_aside(from: &Path, to: &Path) -> Result<()> {
    let what = std::fs::symlink_metadata(from)?;
    if what.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_aside(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if !what.is_file() {
        return Err(led_away(from));
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::copy(from, to)?;
    // It is the only one there is once the add-on is in: on the disk before that.
    std::fs::OpenOptions::new().append(true).open(to).and_then(|file| file.sync_all()).or_else(|e| {
        // (One that may not be written to was copied so, and is there all the same.)
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            Ok(())
        } else {
            Err(e)
        }
    })?;
    Ok(())
}

/// The same, and it is gone from where it was once all of it is there.
fn move_aside(from: &Path, to: &Path) -> Result<()> {
    copy_aside(from, to)?;
    match from.is_dir() {
        true => std::fs::remove_dir_all(from)?,
        false => std::fs::remove_file(from)?,
    }
    journal::note(format!("Moved {} to {}", from.display(), to.display())); // (not shown)
    Ok(())
}

/// Carry out what `doing` says, or nothing of it. `after` is what is kept once it is done.
fn carry_out(dirs: &Dirs, kept: &mut Kept, doing: Doing, after: impl FnOnce(&mut Kept)) -> Result<()> {
    let staging = doing.game.join(&doing.staging);
    kept.spent.retain(|folder| *folder != staging);
    kept.doing.push(doing.clone());
    kept.save(dirs)?;
    let moved = (|| -> Result<()> {
        for (from, to) in &doing.moves {
            let (source, dest) = (doing.game.join(from), doing.game.join(to));
            if !stays_in(&doing.game, from) || !stays_in(&doing.game, to) {
                return Err(led_away(&dest));
            }
            if let Some(folder) = dest.parent() {
                std::fs::create_dir_all(folder)?;
            }
            // (A move would write over what is there without a word on Linux and macOS.)
            if std::fs::symlink_metadata(&dest).is_ok() {
                return Err(changed_meanwhile());
            }
            std::fs::rename(&source, &dest)?;
        }
        Ok(())
    })();
    let done = moved.and_then(|()| {
        let mut new = kept.clone();
        new.doing.retain(|one| *one != doing);
        new.spent.push(staging.clone());
        after(&mut new);
        new.save(dirs)?;
        *kept = new;
        Ok(())
    });
    if let Err(e) = done {
        let whole = doing.undo(dirs);
        if whole {
            kept.doing.retain(|one| *one != doing);
            kept.spent.push(staging.clone());
            let _ = kept.save(dirs);
            let _ = kept.mend(dirs);
        }
        return Err(match (whole, e) {
            (false, _) => Told::new("The game's folder could not be changed as it should be, nor put back as it was.")
                .detail(format!("What is missing is kept in {}. Close the game, then try again.", staging.display()))
                .action(Action::OpenFolder(staging))
                .into(),
            (true, Error::Io(e)) => could_not(e),
            (true, e) => e,
        });
    }
    // The change stands. (What of this fails is done the next time.)
    let _ = kept.mend(dirs);
    Ok(())
}

fn could_not(e: std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::StorageFull {
        return crate::said::no_room_for_game();
    }
    Told::new("The game's folder could not be changed, so everything is as it was.")
        .detail(format!("The game may be open, or its folder may not be yours to change. The system said: {e}"))
        .action(Action::TryAgain)
        .into()
}

fn changed_meanwhile() -> Error {
    Told::new("Something else changed the game's folder meanwhile, so nothing was done.")
        .action(Action::TryAgain)
        .into()
}

/// A folder is never moved away for a file: it is no older copy of what the add-on has, and
/// may be the game's own. (Nor is a file for a folder: see [`stays_in`].)
fn a_folder_is_there(path: &Path) -> Error {
    Told::new("The add-on has a file where a folder is already, so nothing was installed.")
        .detail(path.display().to_string())
        .into()
}

fn game_is_open() -> Error {
    Told::new("Close the game first.")
        .detail("Its files can't be changed while it is open.")
        .action(Action::TryAgain)
        .into()
}

/// Is a game made with Unity open? Asked on Windows alone, where files that are in use
/// cannot be replaced: Windows opens no program for writing while it runs. (Nothing is
/// written.) \[Not yet tried on a real Windows.\]
fn is_open(program: &Path) -> bool {
    const IN_USE: i32 = 32; // ERROR_SHARING_VIOLATION
    cfg!(windows)
        && std::fs::OpenOptions::new().write(true).open(program).is_err_and(|e| e.raw_os_error() == Some(IN_USE))
}

/// The game's folder as it really is, with what is there now: the page that offered it may
/// have been open for days.
struct Target {
    /// Where its files' paths begin: the game's folder, or the one it reads its mods from.
    root: PathBuf,
    versions: Vec<Warcraft>,
    build: Build,
    /// Where a game made with Unity has its libraries, from its folder.
    managed: String,
}

fn target(place: &Place, folder: &GameFolder) -> Result<Target> {
    let gone = || -> Error {
        Told::new("The game isn't in that folder any more.").detail(folder.path.display().to_string()).into()
    };
    let not_for_it = || Error::from(Told::new("This add-on is for another game."));
    let root = std::fs::canonicalize(&folder.path).map_err(|_| gone())?;
    match (place, &folder.game) {
        (Place::Warcraft(wanted), Game::Warcraft(_)) => {
            let here = games::warcraft_in(&root);
            if here.is_empty() {
                return Err(gone());
            }
            let versions: Vec<Warcraft> = here.into_iter().filter(|version| wanted.contains(version)).collect();
            if versions.is_empty() {
                return Err(
                    Told::new("This add-on is for a version of World of Warcraft that isn't on this device.").into()
                );
            }
            Ok(Target { root, versions, build: folder.build, managed: String::new() })
        }
        (Place::BepInEx(number) | Place::BepInExItself(number), Game::Steam(game)) if number == game => {
            let os = if folder.build == Build::Proton { Os::Linux } else { Os::Windows };
            let (build, program) = games::unity_in(&root, os).ok_or_else(gone)?;
            if is_open(&program) {
                return Err(game_is_open());
            }
            Ok(Target { root, versions: Vec::new(), build, managed: String::new() })
        }
        (Place::HollowKnight { .. } | Place::HollowKnightApi { .. }, Game::Steam(HOLLOW_KNIGHT)) => {
            let os = if folder.build == Build::Proton { Os::Linux } else { Os::Windows };
            let (build, program) = games::unity_in(&root, os).ok_or_else(gone)?;
            let managed = games::managed(build, &program).ok_or_else(gone)?;
            if is_open(&program) {
                return Err(game_is_open());
            }
            if let Place::HollowKnightApi { made_for } = place {
                if !games::code_holds(&root.join(&managed).join(games::CODE), made_for) {
                    return Err(Told::new("This isn't made for the version of Hollow Knight on this device.")
                        .detail(format!(
                            "The Modding API changes the game's own code, and this one is for version {made_for}. Nothing was changed."
                        ))
                        .into());
                }
            }
            Ok(Target { root, versions: Vec::new(), build, managed })
        }
        (Place::Kerbal(install), Game::Steam(KERBAL)) => {
            let os = if folder.build == Build::Proton { Os::Linux } else { Os::Windows };
            let (build, program) = games::program_in(&root, os, KERBAL).ok_or_else(gone)?;
            if is_open(&program) {
                return Err(game_is_open());
            }
            let version = games::kerbal_version(&root).ok_or_else(|| {
                Told::new("The version of Kerbal Space Program on this device can't be told, so nothing was changed.")
                    .detail(
                        "In Steam, open the game's properties and have its installed files verified. Then try again.",
                    )
                    .action(Action::TryAgain)
            })?;
            if !install.made_for.fits(&version) {
                return Err(Told::new("This isn't made for the version of Kerbal Space Program on this device.")
                    .detail(format!(
                        "It is made for version {}, and the game is version {version}. Nothing was changed.",
                        install.made_for.said()
                    ))
                    .into());
            }
            Ok(Target { root, versions: Vec::new(), build, managed: String::new() })
        }
        // (Luanti reads them when a world is opened, and keeps none of the files open.)
        (Place::Luanti { .. }, Game::Luanti) if root.is_dir() => {
            Ok(Target { root, versions: Vec::new(), build: folder.build, managed: String::new() })
        }
        (Place::Balatro { .. } | Place::Lovely, Game::Steam(BALATRO)) => {
            let os = if folder.build == Build::Proton { Os::Linux } else { Os::Windows };
            let (build, program) = games::program_in(&root, os, BALATRO).ok_or_else(gone)?;
            if build == Build::Mac {
                // (Lovely is started by a script there, and not by Steam.)
                return Err(Told::new("Mods can't be put into Balatro on a Mac from here yet.").into());
            }
            if is_open(&program) {
                return Err(game_is_open());
            }
            let root = match place {
                Place::Lovely => root,
                _ => folder.mods.as_ref().and_then(|mods| std::fs::canonicalize(mods).ok()).ok_or_else(not_started)?,
            };
            Ok(Target { root, versions: Vec::new(), build, managed: String::new() })
        }
        _ => Err(not_for_it()),
    }
}

fn not_started() -> Error {
    Told::new("Start Balatro once first.")
        .detail("The folder for its mods is where it saves, and is made the first time it starts.")
        .action(Action::TryAgain)
        .into()
}

/// An add-on's name with its maker's before it, as Thunderstore writes it and names its
/// folder: from its id, which stays the same from one version to the next.
fn full_name(id: &AppId) -> Result<String> {
    let mut parts = id.key.rsplit('/');
    let last = parts.next().unwrap_or_default();
    let name = match parts.next() {
        Some(maker) if !last.contains('-') => format!("{maker}-{last}"),
        _ => last.to_string(),
    };
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    match name.chars().all(fits) && !name.starts_with('.') && unpack::wrong_with(&name).is_none() {
        true => Ok(name),
        false => Err(Error::Unsupported("This add-on has no name that a folder can have.".to_string())),
    }
}

/// The launch option without which Steam starts the game with no add-ons, where it needs
/// one. On Linux, Proton uses its own `winhttp.dll` unless told to take the game's; a game
/// built for Linux or a Mac is started through BepInEx's script.
fn launch_option(place: &Place, root: &Path, build: Build) -> Option<String> {
    // (These load their mods by themselves.)
    if matches!(place, Place::HollowKnight { .. } | Place::HollowKnightApi { .. } | Place::Kerbal(_)) {
        return None;
    }
    match build {
        // (Each of Balatro's mods needs Lovely, which is what this is for.)
        Build::Proton if matches!(place, Place::Balatro { .. } | Place::Lovely) => {
            Some("WINEDLLOVERRIDES=\"winmm=n,b\" %command%".to_string()) // (not shown)
        }
        Build::Windows => None,
        Build::Proton => Some("WINEDLLOVERRIDES=\"winhttp=n,b\" %command%".to_string()), // (not shown)
        Build::Linux | Build::Mac => {
            let script = unpack::START.iter().find(|name| root.join(name).is_file())?;
            Some(format!("./{script} %command%")) // (not shown)
        }
    }
}

/// Fetch an add-on, check it, and put it into the game in `folder`. A version of it that is
/// there already is replaced by this one: updating is this too.
///
/// `take_over`: what the person said may be replaced, as `told::Action::TakeOver` named it to
/// them. It holds for what that question was about and nothing else: where another thing is
/// in the way by now, that is a new question.
///
/// `progress` is given how much has come, of how much, and stops it by answering false. To
/// have it in some versions of World of Warcraft only, name only those in the package's
/// `place`. What it needs is not looked at: see [`missing`].
pub fn install(
    http: &dyn Http,
    dirs: &Dirs,
    package: &Package,
    folder: &GameFolder,
    take_over: Option<&str>,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Installed> {
    Ok(install_with(http, dirs, package, folder, None, &mut Yes::to(take_over), progress)?.add_on)
}

/// An add-on that was put in just now.
pub(crate) struct Done {
    pub add_on: Installed,
    /// The version that was in this game until then, if one was.
    pub was: Option<String>,
    /// Where what it took the place of this time is kept.
    pub aside: Option<PathBuf>,
}

/// How an add-on comes into a game together with others.
pub(crate) struct Coming {
    /// Nobody asked for it: another needs it.
    pub needed: bool,
    /// The ids of those that come after it. All else that it needs was seen to be there, or was
    /// put in first.
    pub later: HashSet<String>,
    /// The ids of what was in the game when that was seen to, and of what was put in since.
    pub there: HashSet<String>,
}

/// [`install`], for one of several that are put in with one yes. Without `coming` it was
/// asked for by itself, and what it needs is not looked at.
pub(crate) fn install_with(
    http: &dyn Http,
    dirs: &Dirs,
    package: &Package,
    folder: &GameFolder,
    coming: Option<&Coming>,
    yes: &mut Yes,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Done> {
    // Said before anything is fetched, where it can be known.
    let here = target(&package.place, folder)?;
    against(&Kept::open(dirs)?, package, &here.root)?;
    let build = here.build;
    let package = &package.on(match build {
        Build::Windows | Build::Proton => Os::Windows,
        Build::Linux => Os::Linux,
        Build::Mac => Os::MacOs,
    });
    let secure = "https://"; // (not shown)
    if !package.url.starts_with(secure) {
        return Err(Error::Unsupported("This add-on's file has no secure address, so it was not fetched.".to_string()));
    }
    journal::note(format!("Fetching {}", package.url)); // (not shown)
    let file = dirs.cache.join("addons").join(format!("{}.zip", new_name()));
    let done = fetch(http, package, &file, progress).and_then(|()| {
        let packed = unpack::packed(&file, &package.file_name)?;
        let done = put_in(dirs, package, folder, coming, yes, packed.as_ref().unwrap_or(&file), progress);
        let _ = packed.map(std::fs::remove_file);
        done
    });
    let _ = std::fs::remove_file(&file);
    match &done {
        Ok(_) => journal::note(format!("{} {} is in the game", package.name, package.version)), // (not shown)
        Err(e) => journal::note(format!("Failed: {e}")),                                        // (not shown)
    }
    done
}

/// Is there an add-on in the game that this one can't be with?
fn against(kept: &Kept, package: &Package, root: &Path) -> Result<()> {
    let Place::Kerbal(install) = &package.place else { return Ok(()) };
    let ids: Vec<String> = install.conflicts.iter().map(AppId::to_string).collect();
    match kept.installed.iter().find(|one| ids.contains(&one.id) && same_folder(one.root(), root)) {
        None => Ok(()),
        Some(one) => Err(Told::new(format!("Remove {} first: it doesn't work together with this one.", one.name))
            .that_names_others()
            .detail("The list of this game's mods says so.")
            .into()),
    }
}

fn fetch(
    http: &dyn Http,
    package: &Package,
    file: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    // More than it was said to be is not what was offered, and is not waited for.
    if package.size.is_some_and(|size| size > unpack::MOST_FETCHED) {
        return Err(unpack::too_large());
    }
    let most = package.size.unwrap_or(unpack::MOST_FETCHED);
    let mut over = false;
    let sum = http.download(&package.url, file, &mut |done, total| {
        over |= done > most;
        !over && progress(done, total.or(package.size))
    });
    let sum = match sum {
        Err(Error::Cancelled) if over => return Err(unpack::too_large()),
        sum => sum?,
    };
    let size = std::fs::metadata(file)?.len();
    if let Some(expected) = package.sha256.as_ref().filter(|expected| !expected.eq_ignore_ascii_case(&sum)) {
        return Err(Error::DigestMismatch { expected: expected.clone(), actual: sum });
    }
    if package.size.is_some_and(|expected| expected != size) || size > most {
        return Err(Told::new("The download isn't the size its site says, so nothing was installed.")
            .action(Action::TryAgain)
            .into());
    }
    Ok(())
}

/// The add-on's files as they lie unpacked, and what is to be moved for them.
struct Laid {
    files: Vec<Put>,
    /// The folders that are not there yet for them.
    folders: BTreeSet<String>,
    moves: Vec<(String, String)>,
    originals: Vec<String>,
}

impl Laid {
    fn doing(&self, game: &Path, staging: String) -> Result<Doing> {
        let (moves, folders) = (self.moves.clone(), self.folders.iter().cloned().collect());
        // (Besides the new files, those of the game's own that go back.)
        let from_store = |(from, to): &&(String, String)| from.starts_with(ORIGINALS) && !to.starts_with(STAGING);
        let back = as_they_are(game, moves.iter().filter(from_store))?;
        Ok(Doing { game: game.to_path_buf(), staging, moves, folders, new: [&self.files[..], &back].concat() })
    }
}

fn put_in(
    dirs: &Dirs,
    package: &Package,
    folder: &GameFolder,
    coming: Option<&Coming>,
    yes: &mut Yes,
    file: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Done> {
    let size = std::fs::metadata(file)?.len();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?).map_err(|_| unpack::unreadable())?;
    let entries = unpack::look(&mut zip, size)?;

    // One at a time from here on, also where two of Crumpet's apps are open.
    std::fs::create_dir_all(&dirs.config)?;
    let _turn = Turn::wait(&Kept::file(dirs));
    let mut kept = Kept::open(dirs)?;
    kept.mend(dirs)?;
    let Target { root, versions, build, managed } = target(&package.place, folder)?;
    if kept.doing.iter().any(|doing| same_folder(&doing.game, &root)) {
        return Err(not_mended());
    }
    against(&kept, package, &root)?;
    if let Some(coming) = coming {
        still_has_its_needs(&kept, package, folder, coming)?;
    }
    let mut sorted = match &package.place {
        Place::Warcraft(_) => unpack::for_warcraft(&entries, &versions)?,
        Place::BepInEx(_) => unpack::for_bepinex(&entries, &full_name(&package.id)?)?,
        Place::BepInExItself(_) => unpack::for_the_loader(&entries, build)?,
        Place::Balatro { folder } => unpack::for_balatro(&entries, folder)?,
        Place::Lovely => unpack::for_lovely(&entries)?,
        Place::HollowKnight { folder } => unpack::for_hollow_knight(&entries, &format!("{managed}/Mods"), folder)?, // (not shown)
        Place::HollowKnightApi { .. } => unpack::for_the_modding_api(&entries, &managed)?,
        Place::Kerbal(install) => unpack::for_kerbal(&entries, &install.rules)?,
        Place::Luanti { kind, folder } => unpack::for_luanti(&entries, *kind, folder)?,
    };
    for name in &sorted.left_out {
        journal::note(format!("Left out: {name}")); // (not shown)
    }
    // Each where its folder is on this disk, as that is spelled there.
    let own: Vec<(String, String)> = sorted.own.iter().map(|own| (own.clone(), as_spelled(&root, own))).collect();
    for going in &mut sorted.files {
        let inside = own.iter().find_map(|(own, spelled)| {
            let rest = going.to.strip_prefix(own.as_str())?.strip_prefix('/')?;
            Some(format!("{spelled}/{rest}"))
        });
        going.to = inside.unwrap_or_else(|| as_spelled(&root, &going.to));
        if !stays_in(&root, &going.to) {
            return Err(led_away(&root.join(&going.to)));
        }
    }
    let own: Vec<String> = own.into_iter().map(|(_, spelled)| spelled).collect();

    let versions = folders_of(&versions);
    let (was, brought) = wanted_by_nobody(&kept, package, folder, coming);
    let (before, mut others) = parted(&kept.installed, &package.id, &root, &versions);
    let staging = format!("{STAGING}{}", new_name());
    let (first, aside) = Aside::beside(dirs, &package.name, &before);
    let work = root.join(&staging);
    kept.spent.push(work.clone());
    kept.save(dirs)?;
    let laid = (|| -> Result<Laid> {
        let replaces = matches!(package.place, Place::HollowKnightApi { .. });
        let going: Vec<&str> = sorted.files.iter().map(|going| going.to.as_str()).collect();
        let Originals { mut moves, back, kept: originals, stay } =
            Originals::find(&root, &before, &staging, if replaces { &going } else { &[] })?;
        // (Somebody else's, which may be newer or older: theirs is replaced with their yes,
        // and put back as the game's own would be.)
        let code = originals.iter().find(|path| path.ends_with(games::CODE) && stay.contains(*path));
        let code = code.filter(|code| games::code_holds(&root.join(code), "ModHooks")); // (not shown)
        moves.extend(leaving(&root, &before, &staging, &aside, &stay)?);
        moves.extend(back);
        let mut away: HashSet<String> = moves.iter().map(|(from, _)| from.to_lowercase()).collect();
        let in_way = standing_there(&root, &own, &sorted.files, &before, &others, &away)?;
        let named = code.map(|code| (code, package.name.as_str()));
        let named = named.into_iter().chain(in_way.iter().map(|path| (path, path.rsplit('/').next().unwrap_or(path))));
        let (paths, names): (Vec<String>, Vec<String>) =
            named.map(|(path, name)| (path.clone(), name.to_string())).unzip();
        if !paths.is_empty() {
            let this = InTheWay { id: package.id.to_string(), root: root.clone(), paths, names };
            yes.is_for(dirs, &mut kept, this)?;
        }
        for path in &in_way {
            copy_aside(&root.join(path), &aside.folder.join(path))?;
            moves.push((path.clone(), format!("{staging}/old/{path}"))); // (not shown)
            away.insert(path.to_lowercase());
        }
        // Settings of its own that are there from before stay its own.
        let was = before.iter().flat_map(|one| &one.files).filter(|put| put.settings);
        let mut files: Vec<Put> = was.filter(|put| root.join(&put.path).is_file()).cloned().collect();
        for going in &sorted.files {
            if going.settings && std::fs::symlink_metadata(root.join(&going.to)).is_ok() {
                continue;
            }
            let at = format!("{staging}/new/{}", going.to); // (not shown)
            let sha256 = unpack::write(&mut zip, &going.entry, &root.join(&at), &mut || progress(size, Some(size)))?;
            files.push(Put { path: going.to.clone(), size: going.entry.size, sha256, settings: going.settings });
            moves.push((at, going.to.clone()));
        }
        // The scripts that start a game are of no use unless they may be run (by Steam,
        // once the person has said so there).
        #[cfg(unix)]
        for name in unpack::START {
            use std::os::unix::fs::PermissionsExt;
            let script = work.join("new").join(name);
            if script.is_file() {
                std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
            }
        }
        reach_the_disk(&work);
        let stores: Vec<String> = originals.iter().map(|path| store(path)).collect();
        let paths = files.iter().map(|put| put.path.as_str()).chain(stores.iter().map(String::as_str));
        let folders = missing_folders(&root, paths, &in_way);
        Ok(Laid { files, folders, moves, originals })
    })();
    let (doing, laid) = match laid.and_then(|laid| Ok((laid.doing(&root, staging)?, laid))) {
        Ok(laid) => laid,
        Err(e) => {
            aside.forget();
            let _ = kept.mend(dirs);
            return Err(match e {
                Error::Io(e) => could_not(e),
                e => e,
            });
        }
    };

    let mut folders = laid.folders.clone();
    folders.extend(before.iter().flat_map(|one| one.folders.iter().cloned()));
    let done = Installed {
        id: package.id.to_string(),
        name: package.name.clone(),
        version: package.version.clone(),
        game: folder.path.clone(),
        outside: folder.mods.clone().filter(|_| matches!(package.place, Place::Balatro { .. })),
        steam: match folder.game {
            Game::Steam(number) => number,
            Game::Warcraft(_) | Game::Luanti => 0,
        },
        versions,
        files: laid.files,
        originals: laid.originals,
        folders: folders.into_iter().collect(),
        installed_at: now_unix(),
        needs_launch_option: None,
        replaced: first.or_else(|| aside.made()),
        needs: what_meets(&others, package, folder),
        brought,
    };
    // (It can be in another version of World of Warcraft, too.)
    others.iter_mut().filter(|one| is_in(one, &package.id, folder)).for_each(|one| one.brought = brought);
    let mut result = done.clone();
    let carried = carry_out(dirs, &mut kept, doing, |kept| {
        // (Which script there is to start it with is known once it is there.)
        result.needs_launch_option = match folder.game {
            Game::Steam(_) => launch_option(&package.place, &root, build),
            Game::Warcraft(_) | Game::Luanti => None,
        };
        result.folders = still_used(&root, &result.folders);
        kept.installed = others;
        kept.installed.push(result.clone());
    });
    if let Err(e) = carried {
        aside.forget();
        return Err(e);
    }
    Ok(Done { add_on: result, was, aside: aside.made() })
}

/// Is this that add-on, in the game in `folder`?
fn is_in(one: &Installed, id: &AppId, folder: &GameFolder) -> bool {
    one.id == id.to_string() && same_folder(&one.game, &folder.path)
}

/// What an add-on needs was seen to before its file was fetched, which can take minutes. One
/// that is gone since, as another window may have taken it out, is not gone without; nor is
/// what those need in turn.
fn still_has_its_needs(kept: &Kept, package: &Package, folder: &GameFolder, coming: &Coming) -> Result<()> {
    let id = package.id.to_string();
    let to_come = |needed: &String| *needed == id || coming.later.contains(needed);
    let entries = |id: &String| {
        let its = move |one: &&Installed| one.id == *id && same_folder(&one.game, &folder.path);
        kept.installed.iter().filter(its).collect::<Vec<_>>()
    };
    // (One that is there in an older version, or in another version of World of Warcraft, is
    // as it was when that was looked at.)
    let missing = missing_of(kept, package, folder).into_iter().map(|(needed, _)| needed.to_string());
    let mut is_gone = missing.into_iter().any(|needed| !to_come(&needed) && entries(&needed).is_empty());
    // (Further down, only what was there counts: the rest is somebody else's, or the person did
    // without it before.)
    let mut seen = HashSet::new();
    let mut waiting = what_meets(&kept.installed, package, folder);
    while let Some(needed) = waiting.pop() {
        if to_come(&needed) || !seen.insert(needed.clone()) {
            continue;
        }
        let its = entries(&needed);
        is_gone |= its.is_empty() && coming.there.contains(&needed);
        waiting.extend(its.iter().flat_map(|one| one.needs.iter().cloned()));
    }
    match is_gone {
        false => Ok(()),
        true => {
            Err(Told::new("Something this add-on needs was taken out of the game meanwhile, so it was not installed.")
                .action(Action::TryAgain)
                .into())
        }
    }
}

/// The version of an add-on that is in the game now, and whether nobody will have asked for it
/// once this one is in.
///
/// One that is there as somebody asked for it stays that, whatever needs it now. Asked for by
/// itself, one that only came with another is the person's from then on; not with an update,
/// which is offered for all that is there, whoever wanted it. (One that came in only since is
/// not what they were offered an update for.)
fn wanted_by_nobody(
    kept: &Kept,
    package: &Package,
    folder: &GameFolder,
    coming: Option<&Coming>,
) -> (Option<String>, bool) {
    let its: Vec<&Installed> = kept.installed.iter().filter(|one| is_in(one, &package.id, folder)).collect();
    let is_needed = coming.is_some_and(|coming| coming.needed);
    let was_there = coming.is_none_or(|coming| coming.there.contains(&package.id.to_string()));
    let is_update = was_there && its.iter().any(|one| older(&package.place, &one.version, &package.version));
    (its.first().map(|one| one.version.clone()), (is_needed || is_update) && its.iter().all(|one| one.brought))
}

/// See what was unpacked onto the disk before it takes the place of what was there: all at
/// once, since an add-on can have thousands of files, and asking for each takes minutes on
/// a slow disk. Only Linux can be asked so. Elsewhere the power going within seconds of an
/// install may leave a file empty, which installing the add-on again puts right.
fn reach_the_disk(folder: &Path) {
    #[cfg(target_os = "linux")]
    if let Ok(folder) = std::fs::File::open(folder) {
        use std::os::fd::AsRawFd;
        // SAFETY: the file is open for as long as the call takes, and nothing is changed.
        unsafe { libc::syncfs(folder.as_raw_fd()) };
    }
    #[cfg(not(target_os = "linux"))]
    let _ = folder;
}

fn not_mended() -> Error {
    Told::new("An earlier change to this game's add-ons did not finish, and can't be taken back yet.")
        .detail("Close the game, then try again.")
        .action(Action::TryAgain)
        .into()
}

/// A folder in Crumpet's own for what an add-on takes the place of. Made once something
/// goes into it.
struct Aside {
    folder: PathBuf,
}

impl Aside {
    fn new(dirs: &Dirs, name: &str) -> Aside {
        let name: String = name.chars().filter(char::is_ascii_alphanumeric).take(40).collect();
        let folder = format!("{}-{name}-{}", now_unix(), &new_name()[..6]);
        Aside { folder: dirs.config.join("addons-replaced").join(folder) } // (not shown)
    }

    /// For the next version of an add-on that is there already (`its`): in the folder where
    /// what the first one took the place of is kept, so that this stays known. That folder,
    /// and the one for now.
    fn beside(dirs: &Dirs, name: &str, its: &[Installed]) -> (Option<PathBuf>, Aside) {
        let Aside { folder } = Aside::new(dirs, name);
        // (What the record says is only written to where it is one of Crumpet's.)
        let ours = |first: &&PathBuf| first.parent() == folder.parent() && first.is_dir();
        let first = its.iter().find_map(|one| one.replaced.as_ref().filter(ours)).cloned();
        let folder = match (&first, folder.file_name()) {
            (Some(first), Some(name)) => first.join(name),
            _ => folder,
        };
        (first, Aside { folder })
    }

    /// The folder, if anything went into it.
    fn made(&self) -> Option<PathBuf> {
        self.folder.is_dir().then(|| self.folder.clone())
    }

    /// Nothing came of it: what was copied is still where it was.
    fn forget(&self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// What is kept of add-on `id` in this game and these versions of it, and all the rest. An
/// add-on in two versions of World of Warcraft can be updated in one of them: what is kept
/// of it is then parted.
fn parted(all: &[Installed], id: &AppId, root: &Path, versions: &[String]) -> (Vec<Installed>, Vec<Installed>) {
    let id = id.to_string();
    let (mut its, mut others) = (Vec::new(), Vec::new());
    for one in all {
        if one.id != id || !same_folder(one.root(), root) {
            others.push(one.clone());
            continue;
        }
        let stays: Vec<String> = one.versions.iter().filter(|version| !versions.contains(version)).cloned().collect();
        if stays.is_empty() {
            its.push(one.clone());
            continue;
        }
        let of = |path: &str, versions: &[String]| {
            versions.iter().any(|version| path.split('/').next().is_some_and(|top| top.eq_ignore_ascii_case(version)))
        };
        let part = |versions: &[String]| Installed {
            versions: one.versions.iter().filter(|version| versions.contains(version)).cloned().collect(),
            files: one.files.iter().filter(|put| of(&put.path, versions)).cloned().collect(),
            folders: one.folders.iter().filter(|path| of(path, versions)).cloned().collect(),
            ..one.clone()
        };
        others.push(part(&stays));
        if one.versions.iter().any(|version| versions.contains(version)) {
            its.push(part(versions));
        }
    }
    (its, others)
}

/// Where a file of the game's own is kept.
fn store(path: &str) -> String {
    format!("{ORIGINALS}/{path}")
}

/// What is done with the files of the game's own that an add-on takes the place of.
#[derive(Default)]
struct Originals {
    /// To be done before anything else.
    moves: Vec<(String, String)>,
    /// To be done once the add-on's old files are gone: the game's own go back.
    back: Vec<(String, String)>,
    /// Which are kept from now on.
    kept: Vec<String>,
    /// Paths where the game's own file stands now, not the add-on's: Steam has put a newer one
    /// there, or had Steam check the game's files. None of these is taken out with the add-on.
    stay: HashSet<String>,
}

impl Originals {
    /// `its`: the add-on as it is in the game now. `going`: the paths it will have from now on
    /// where it may replace the game's own; none when it is taken out.
    fn find(root: &Path, its: &[Installed], staging: &str, going: &[&str]) -> Result<Originals> {
        let mut found = Originals::default();
        let is_kept = |path: &str| its.iter().any(|one| one.originals.iter().any(|kept| kept == path));
        let is_there = |path: &str| {
            let is_file = std::fs::symlink_metadata(root.join(path)).is_ok_and(|there| there.is_file());
            plain(path) && stays_in(root, path) && is_file
        };
        let old = its.iter().flat_map(|one| &one.originals).map(String::as_str);
        let mut paths: Vec<&str> = going.iter().copied().chain(old).collect();
        paths.sort_unstable();
        paths.dedup();
        for path in paths {
            let its_own = its.iter().flat_map(|one| &one.files).find(|put| put.path == path);
            let state = its_own.map(|put| now(root, put)).transpose()?;
            let stored = store(path);
            // The game's own stands there now, and what was kept of it is out of date.
            if is_there(path) && state != Some(Now::AsPut) {
                if is_there(&stored) {
                    found.moves.push((stored.clone(), format!("{staging}/old/{stored}")));
                    // (not shown)
                }
                if going.contains(&path) {
                    found.moves.push((path.to_string(), stored));
                    found.kept.push(path.to_string());
                }
                found.stay.insert(path.to_string());
            } else if !is_kept(path) {
                continue;
            } else if !is_there(&stored) {
                return Err(Told::new("The game's own files that were kept are gone, so nothing was changed.")
                    .detail(
                        "In Steam, open the game's properties and have its installed files verified. Then try again.",
                    )
                    .action(Action::TryAgain)
                    .into());
            } else if going.contains(&path) {
                found.kept.push(path.to_string());
            } else {
                found.back.push((stored, path.to_string()));
            }
        }
        Ok(found)
    }
}

/// The moves that take an add-on's files out, except its settings and what of the game's own
/// is to `stay`. One that was changed since it was put there is copied aside first: somebody's
/// work may be in it.
fn leaving(
    root: &Path,
    its: &[Installed],
    staging: &str,
    aside: &Aside,
    stay: &HashSet<String>,
) -> Result<Vec<(String, String)>> {
    let mut moves = Vec::new();
    for put in its.iter().flat_map(|one| &one.files).filter(|put| !put.settings && !stay.contains(&put.path)) {
        let now = now(root, put)?;
        if now == Now::Changed {
            copy_aside(&root.join(&put.path), &aside.folder.join(&put.path))?;
        }
        if now != Now::Gone {
            moves.push((put.path.clone(), format!("{staging}/old/{}", put.path)));
            // (not shown)
        }
    }
    Ok(moves)
}

/// Is `path` this folder, or in it?
fn in_folder(path: &str, folder: &str) -> bool {
    let (path, folder) = (path.to_lowercase(), folder.to_lowercase());
    path.strip_prefix(&folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// What stands where the add-on goes and is not Crumpet's: each folder of the add-on's own
/// that is there already, or the single files in the way. What another of Crumpet's add-ons
/// has put there is never replaced: that one has to go first. Nor is a folder for a single
/// file.
fn standing_there(
    root: &Path,
    own: &[String],
    files: &[unpack::Going],
    before: &[Installed],
    others: &[Installed],
    away: &HashSet<String>,
) -> Result<Vec<String>> {
    let others: Vec<&Installed> = others.iter().filter(|one| same_folder(one.root(), root)).collect();
    let taken_by = |folder: &str| others.iter().find(|one| one.files.iter().any(|put| in_folder(&put.path, folder)));
    let another = |one: &Installed| -> Error {
        Told::new(format!("Remove {} first: it has files in the same place.", one.name)).that_names_others().into()
    };
    let mut found: Vec<String> = Vec::new();
    for folder in own {
        if let Some(one) = taken_by(folder) {
            return Err(another(one));
        }
        let path = root.join(folder);
        let ours = before.iter().flat_map(|one| &one.files).any(|put| in_folder(&put.path, folder));
        match std::fs::symlink_metadata(&path) {
            // (Also a link: whoever makes add-ons has theirs so. It is in the way, and is
            // not taken over, since what it leads to is not copied.)
            Ok(there) if !there.is_dir() => found.push(folder.clone()),
            Ok(_) if !ours && std::fs::read_dir(&path)?.next().is_some() => found.push(folder.clone()),
            _ => {}
        }
    }
    for going in files.iter().filter(|going| !going.settings) {
        if found.iter().any(|folder| in_folder(&going.to, folder)) || away.contains(&going.to.to_lowercase()) {
            continue;
        }
        if let Ok(there) = std::fs::symlink_metadata(root.join(&going.to)) {
            if let Some(one) = taken_by(&going.to) {
                return Err(another(one));
            }
            if there.is_dir() {
                return Err(a_folder_is_there(&root.join(&going.to)));
            }
            found.push(going.to.clone());
        }
    }
    Ok(found)
}

/// The folders on the way to these files that are not there yet, or are in one that is
/// about to go.
fn missing_folders<'a>(root: &Path, files: impl Iterator<Item = &'a str>, going: &[String]) -> BTreeSet<String> {
    let mut folders = BTreeSet::new();
    let is_there = |folder: &str| root.join(folder).is_dir() && !going.iter().any(|one| in_folder(folder, one));
    for file in files {
        let mut rest = file;
        while let Some((folder, _)) = rest.rsplit_once('/') {
            if folders.contains(folder) || is_there(folder) {
                break;
            }
            folders.insert(folder.to_string());
            rest = folder;
        }
    }
    folders
}

/// Take away those of the folders that were made for an add-on and are empty now, and say
/// which are still there.
fn still_used(root: &Path, folders: &[String]) -> Vec<String> {
    let mut deepest: Vec<&String> = folders.iter().filter(|folder| plain(folder)).collect();
    deepest.sort_by_key(|folder| std::cmp::Reverse(folder.split('/').count()));
    for folder in deepest {
        let path = root.join(folder);
        // (Removing a link to a folder removes the link, on Windows: it is not ours.)
        if stays_in(root, folder) && std::fs::symlink_metadata(&path).is_ok_and(|there| there.is_dir()) {
            // (One with anything in it is not removed by this.)
            let _ = std::fs::remove_dir(&path);
        }
    }
    folders.iter().filter(|folder| root.join(folder).is_dir()).cloned().collect()
}

/// Every add-on Crumpet put into a game on this device.
pub fn installed(dirs: &Dirs) -> Result<Vec<Installed>> {
    Ok(Kept::open(dirs)?.installed)
}

/// Take an add-on out of its game: the files that were put there for it and the folders
/// made for it, where nothing else is in them. Files of it that were changed since are
/// copied into a folder of Crumpet's first, and settings that were changed stay.
pub fn remove(dirs: &Dirs, add_on: &Installed) -> Result<Removed> {
    Ok(remove_if(dirs, add_on, |_| true)?.unwrap_or_default())
}

/// [`remove`], if it `may` go as things are when its turn comes: that is given all that is in
/// any game then. None where it stays.
pub(crate) fn remove_if(
    dirs: &Dirs,
    add_on: &Installed,
    may: impl FnOnce(&[Installed]) -> bool,
) -> Result<Option<Removed>> {
    std::fs::create_dir_all(&dirs.config)?;
    let _turn = Turn::wait(&Kept::file(dirs));
    let mut kept = Kept::open(dirs)?;
    kept.mend(dirs)?;
    let its = |one: &Installed| one.id == add_on.id && one.game == add_on.game && one.versions == add_on.versions;
    let Some(one) = kept.installed.iter().find(|one| its(one)).cloned() else {
        // (Another window may have put it into more versions of World of Warcraft meanwhile.)
        let still_there = kept.installed.iter().any(|one| one.id == add_on.id && one.game == add_on.game);
        return Err(match still_there {
            true => changed_meanwhile(),
            false => Error::NotFound("This add-on isn't installed any more.".to_string()),
        });
    };
    if !may(&kept.installed) {
        return Ok(None);
    }
    let Ok(root) = std::fs::canonicalize(one.root()) else {
        // The game may be gone, or on a disk that is not here now. Which of them it is
        // shows by the folder it is in: with that gone too, nothing is forgotten.
        if !one.root().parent().is_some_and(Path::is_dir) {
            return Err(Told::new("The disk this game is on isn't here.")
                .detail(one.game.display().to_string())
                .action(Action::TryAgain)
                .into());
        }
        kept.installed.retain(|one| !its(one));
        kept.save(dirs)?;
        return Ok(Some(Removed::default()));
    };
    if kept.doing.iter().any(|doing| same_folder(&doing.game, &root)) {
        return Err(not_mended());
    }
    if one.steam != 0 && games::program_in(&one.game, Os::Windows, one.steam).is_some_and(|(_, at)| is_open(&at)) {
        return Err(game_is_open());
    }
    let staging = format!("{STAGING}{}", new_name());
    let aside = Aside::new(dirs, &one.name);
    let taken_out = taking_out(&root, &one, staging, &aside);
    let done = taken_out.and_then(|(doing, left)| {
        carry_out(dirs, &mut kept, doing, |kept| {
            kept.installed.retain(|one| !its(one));
            still_used(&root, &one.folders);
        })?;
        Ok(left)
    });
    match done {
        Ok(left) => Ok(Some(Removed { left, kept: aside.made() })),
        Err(e) => {
            aside.forget();
            Err(match e {
                Error::Io(e) => could_not(e),
                e => e,
            })
        }
    }
}

/// What is to be done to take an add-on out, and which of its settings stay.
fn taking_out(root: &Path, one: &Installed, staging: String, aside: &Aside) -> Result<(Doing, Vec<PathBuf>)> {
    let its = std::slice::from_ref(one);
    let Originals { mut moves, back, stay, .. } = Originals::find(root, its, &staging, &[])?;
    moves.extend(leaving(root, its, &staging, aside, &stay)?);
    let new = as_they_are(root, &back)?;
    moves.extend(back);
    let mut left = Vec::new();
    for put in one.files.iter().filter(|put| put.settings) {
        match now(root, put)? {
            Now::AsPut => moves.push((put.path.clone(), format!("{staging}/old/{}", put.path))), // (not shown)
            Now::Changed => left.push(root.join(&put.path)),
            Now::Gone => {}
        }
    }
    Ok((Doing { game: root.to_path_buf(), staging, moves, new, ..Doing::default() }, left))
}

/// Put back what an add-on took the place of, once that add-on is out of the game again.
pub(crate) fn put_back(dirs: &Dirs, add_on: &Installed, aside: &Path) -> Result<()> {
    let _turn = Turn::wait(&Kept::file(dirs));
    let mut kept = Kept::open(dirs)?;
    kept.mend(dirs)?;
    let root = std::fs::canonicalize(add_on.root())?;
    let staging = format!("{STAGING}{}", new_name());
    let work = root.join(&staging);
    kept.spent.push(work.clone());
    kept.save(dirs)?;
    let (files, folders) = inside(aside)?;
    let doing = match putting_back(&root, files, staging, aside) {
        Ok(doing) => doing,
        Err(e) => {
            let _ = kept.mend(dirs);
            return Err(e);
        }
    };
    carry_out(dirs, &mut kept, doing, |_| {})?;
    for folder in folders.iter().filter(|folder| stays_in(&root, folder)) {
        std::fs::create_dir_all(root.join(folder))?;
    }
    let _ = std::fs::remove_dir_all(aside);
    Ok(())
}

/// What is to be done to have these files, which are kept in `aside`, back in the game.
fn putting_back(root: &Path, files: Vec<String>, staging: String, aside: &Path) -> Result<Doing> {
    let folders = missing_folders(root, files.iter().map(String::as_str), &[]).into_iter().collect();
    let moves: Vec<_> = files.into_iter().map(|path| (format!("{staging}/new/{path}"), path)).collect(); // (not shown)
    copy_aside(aside, &root.join(&staging).join("new"))?;
    let new = as_they_are(root, &moves)?;
    Ok(Doing { game: root.to_path_buf(), staging, moves, folders, new })
}

/// The files in a folder and the folders in it, however deep, by their paths from there.
fn inside(folder: &Path) -> Result<(Vec<String>, Vec<String>)> {
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    let mut waiting = vec![String::new()];
    while let Some(next) = waiting.pop() {
        for entry in std::fs::read_dir(folder.join(&next))? {
            let entry = entry?;
            let name =
                entry.file_name().into_string().map_err(|_| std::io::Error::other("a name that can't be read"))?; // (not shown)
            let path = if next.is_empty() { name } else { format!("{next}/{name}") };
            match entry.file_type()?.is_dir() {
                true => {
                    waiting.push(path.clone());
                    folders.push(path);
                }
                false => files.push(path),
            }
        }
    }
    Ok((files, folders))
}

/// Remember where the person has World of Warcraft, if it really is there. They may choose
/// the folder it is in, or one inside it.
pub fn remember_folder(dirs: &Dirs, platform: &crumpet_fetch::platform::Platform, path: &Path) -> Result<GameFolder> {
    let path = games::meant_by(path)?;
    std::fs::create_dir_all(&dirs.config)?;
    let _turn = Turn::wait(&Kept::file(dirs));
    let mut kept = Kept::open(dirs)?;
    if !kept.folders.iter().any(|known| same_folder(known, &path)) {
        kept.folders.push(path.clone());
        kept.save(dirs)?;
    }
    let all = find_game(dirs, platform, &Place::Warcraft(Warcraft::ALL.to_vec()));
    all.into_iter().find(|folder| same_folder(&folder.path, &path)).ok_or_else(changed_meanwhile)
}

/// Is what loads mods in this game (BepInEx, Lovely for Balatro, the Modding API for Hollow
/// Knight), whoever put it there? No longer, once Steam has put a new version of Hollow Knight
/// in its place.
pub fn loader_is_here(folder: &GameFolder) -> bool {
    if folder.game == Game::Steam(BALATRO) {
        // (Lovely went by another of Windows' names before.)
        return [unpack::LOVELY, "version.dll"].iter().any(|name| folder.path.join(name).is_file());
        // (not shown)
    }
    if folder.game == Game::Steam(HOLLOW_KNIGHT) {
        return games::modding_api_is_in(&folder.path, folder.build);
    }
    let core = folder.path.join("BepInEx").join("core"); // (not shown)
    let names = std::fs::read_dir(core).into_iter().flatten().flatten();
    names.filter_map(|entry| entry.file_name().into_string().ok()).any(|name| {
        let low = name.to_lowercase();
        low.starts_with("bepinex") && low.ends_with(".dll") // (not shown)
    })
}

/// Is this add-on among the game's mods, put there by somebody else? By the name of its
/// folder, which people leave as it was when they unpacked it: `smods-main` is `smods`. In
/// Kerbal it may be a library by itself (`ModuleManager.4.2.3.dll`). No other file counts:
/// `ModuleManager.ConfigCache` stays behind when ModuleManager is taken out. So may a folder,
/// with the settings that the game wrote into it: it has to hold a mod.
fn put_by_somebody(folder: &GameFolder, id: &AppId) -> bool {
    let mods = match folder.game {
        Game::Steam(HOLLOW_KNIGHT) => {
            let os = if folder.build == Build::Proton { Os::Linux } else { Os::Windows };
            let found = games::unity_in(&folder.path, os);
            found.and_then(|(build, program)| Some(folder.path.join(games::managed(build, &program)?).join("Mods")))
        }
        Game::Steam(KERBAL) => Some(folder.path.join("GameData")), // (not shown)
        Game::Luanti => Some(folder.path.join("mods")),            // (not shown)
        _ => folder.mods.as_ref().map(|mods| mods.join("Mods")),   // (not shown)
    };
    let name = id.key.rsplit('/').next().unwrap_or_default().to_lowercase();
    // (Steamodded's project has a short name, and its folder often the long one.)
    let names = [name.as_str(), if name == "smods" { "steamodded" } else { &name }]; // (not shown)
    let entries = mods.into_iter().flat_map(std::fs::read_dir).flatten().flatten();
    entries.filter_map(|entry| Some((entry.path(), entry.file_name().into_string().ok()?))).any(|(path, there)| {
        let (is_folder, there) = (path.is_dir(), there.to_lowercase());
        let library = there.strip_suffix(".dll").filter(|_| folder.game == Game::Steam(KERBAL)); // (not shown)
        let Some(there) = (if is_folder { Some(there.as_str()) } else { library }) else { return false };
        // (A key has a dash where a name has what a key can't hold: `Pale Court` is `Pale-Court`.)
        let there = there.replace(|c: char| !(c.is_alphanumeric() || "-_.".contains(c)), "-");
        let is_named = names.into_iter().any(|name| there.strip_prefix(name).is_some_and(only_says_which));
        is_named && (!is_folder || holds(&path, "", 6, &|path| is_of_a_mod(&folder.game, path)))
    })
}

/// Is a file of the wanted kind in this folder, or in one so many deeper? Each is asked about
/// by its path from the first, in small letters; `within` is the way there.
fn holds(folder: &Path, within: &str, deeper: usize, wanted: &dyn Fn(&str) -> bool) -> bool {
    std::fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| {
        let path = format!("{within}{}", entry.file_name().to_string_lossy().to_lowercase());
        match entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            true => deeper > 0 && holds(&entry.path(), &format!("{path}/"), deeper - 1, wanted),
            false => wanted(&path),
        }
    })
}

/// Is this the file of a mod, by which the game knows that there is one? (What the game writes
/// for a mod of Kerbal's is in the mod's folder `PluginData`.)
fn is_of_a_mod(game: &Game, path: &str) -> bool {
    let ends = |end: &str| path.ends_with(end);
    let name = path.rsplit('/').next().unwrap_or(path);
    match game {
        Game::Steam(KERBAL) => (ends(".dll") || ends(".cfg")) && !path.split('/').any(|part| part == "plugindata"), // (not shown)
        Game::Steam(HOLLOW_KNIGHT) => ends(".dll"), // (not shown)
        Game::Luanti => matches!(name, "init.lua" | "mod.conf" | "modpack.conf" | "modpack.txt"), // (not shown)
        _ => ends(".lua") || (ends(".toml") && path.contains("lovely")), // (not shown)
    }
}

/// Is what follows an add-on's name there no more than which of its versions it is: `-main`,
/// as GitHub packs a project, or a version (`-1.2.3`, `_v2`)? Another add-on may begin with the
/// same name: `mobs_sky` is not `mobs`.
fn only_says_which(rest: &str) -> bool {
    let Some(rest) = rest.strip_prefix(['-', '_', '.']) else { return rest.is_empty() };
    let number = rest.strip_prefix('v').unwrap_or(rest);
    let (number, more) =
        number.split_at(number.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(number.len()));
    // (A figure alone may be part of a name: `mobs_2`.)
    let is_version =
        number.starts_with(|c: char| c.is_ascii_digit()) && (number.contains('.') || rest.starts_with('v'));
    matches!(rest, "main" | "master")
        || (is_version && (more.is_empty() || crumpet_fetch::version::is_prerelease(more)))
}

/// Which add-ons this one needs that Crumpet has not put into the game in `folder`, or only
/// in an older version than it names. Install them first, in the order [`plan`] gives.
///
/// A loader that somebody else put there counts as there, whatever its version, and so does a
/// mod of Balatro's: it is the person's, and asking for it would stop at theirs every time.
pub fn missing(dirs: &Dirs, package: &Package, folder: &GameFolder) -> Result<Vec<(AppId, String)>> {
    Ok(missing_of(&Kept::open(dirs)?, package, folder))
}

fn missing_of(kept: &Kept, package: &Package, folder: &GameFolder) -> Vec<(AppId, String)> {
    let into: Vec<String> = match (&package.place, &folder.game) {
        (Place::Warcraft(wanted), Game::Warcraft(here)) => {
            folders_of(&here.iter().copied().filter(|version| wanted.contains(version)).collect::<Vec<_>>())
        }
        _ => Vec::new(),
    };
    let here: Vec<&Installed> = kept.installed.iter().filter(|one| same_folder(&one.game, &folder.path)).collect();
    let is_there = |(id, version): &&(AppId, String)| {
        if does_as_well(&here, &package.place, id).is_some() {
            return true;
        }
        let id_text = id.to_string();
        let new_enough: Vec<&&Installed> = here
            .iter()
            .filter(|one| one.id == id_text)
            .filter(|one| version.is_empty() || !older(&package.place, &one.version, version))
            .collect();
        let known = here.iter().any(|one| one.id == id_text);
        let is_loader = ["bepinexpack", "/lovely-injector", "/hk-modding/api"]
            .iter()
            .any(|name| id.key.to_lowercase().contains(name)); // (not shown)
        let by_somebody = || (is_loader && loader_is_here(folder)) || put_by_somebody(folder, id);
        match into.is_empty() {
            // (Steam replaces the Modding API with every new version of the game.)
            true if is_loader && known => !new_enough.is_empty() && loader_is_here(folder),
            true => !new_enough.is_empty() || (!known && by_somebody()),
            false => into.iter().all(|version| new_enough.iter().any(|one| one.versions.contains(version))),
        }
    };
    package.needs.iter().filter(|need| !is_there(need)).cloned().collect()
}

/// Is this version of an add-on older than that one? Kerbal's list has rules of its own.
pub(crate) fn older(place: &Place, is: &str, than: &str) -> bool {
    match place {
        Place::Kerbal(_) => crumpet_fetch::version::compare_deb(is, than).is_lt(),
        _ => crumpet_fetch::version::is_newer(than, is),
    }
}

/// Another add-on that is there and does as well as the one that is needed, whatever its
/// version.
fn does_as_well<'a>(here: &[&'a Installed], place: &Place, needed: &AppId) -> Option<&'a Installed> {
    let Place::Kerbal(install) = place else { return None };
    let instead = install.instead.iter().filter(|(id, _)| id == needed);
    let mut instead = instead.map(|(_, other)| other.to_string());
    instead.find_map(|other| here.iter().find(|one| one.id == other).copied())
}

/// The ids of what this add-on does not work without, each as what it is met by in this game:
/// that itself, or another that does as well. While this one is there, those are to stay.
fn what_meets(all: &[Installed], package: &Package, folder: &GameFolder) -> Vec<String> {
    let here: Vec<&Installed> = all.iter().filter(|one| same_folder(&one.game, &folder.path)).collect();
    let met_by = |(id, version): &(AppId, String)| {
        let text = id.to_string();
        let good =
            |one: &&Installed| one.id == text && (version.is_empty() || !older(&package.place, &one.version, version));
        let itself = here.iter().any(good);
        does_as_well(&here, &package.place, id).filter(|_| !itself).map_or(text, |other| other.id.clone())
    };
    package.needs.iter().map(met_by).collect()
}

/// The order to install these in: each after what it needs, as far as that is among them.
/// Two that need each other are each there once, in the order they came up. Of one add-on
/// in two versions, the newer.
pub fn plan(packages: &[Package]) -> Vec<&Package> {
    let mut newest: Vec<&Package> = Vec::new();
    for package in packages {
        match newest.iter_mut().find(|one| one.id == package.id) {
            Some(one) if crumpet_fetch::version::is_newer(&package.version, &one.version) => *one = package,
            Some(_) => {}
            None => newest.push(package),
        }
    }
    let at = |id: &AppId| newest.iter().position(|one| one.id == *id);
    let mut begun = vec![false; newest.len()];
    let mut order = Vec::new();
    for first in 0..newest.len() {
        // (Its own list of what waits, not calls within calls: a long chain of needs, as
        // somebody could write one, would be too deep for those.)
        let mut waiting = vec![(first, false)];
        while let Some((this, needs_are_in)) = waiting.pop() {
            if needs_are_in {
                order.push(newest[this]);
            } else if !std::mem::replace(&mut begun[this], true) {
                waiting.push((this, true));
                waiting.extend(newest[this].needs.iter().rev().filter_map(|(id, _)| Some((at(id)?, false))));
            }
        }
    }
    order
}

#[cfg(test)]
mod tests;
