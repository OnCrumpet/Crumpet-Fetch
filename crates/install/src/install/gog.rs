//! Installing a game from the person's own GOG library.
//!
//! GOG sells games as installers anyone who owns them may download and keep. The store
//! fetches one with the person's sign-in (`gog_account`), checks it, and sets it up:
//!
//! - **A Linux installer** is a zip with a script in front of it. The game is the
//!   part of the zip under `data/noarch/`, and is taken out of it into a folder of its
//!   own under the store's Applications folder (`Applications/GOG/<game>/`), started
//!   by the `start.sh` every such game has. The script itself is never run: it would
//!   ask where to put things and write a menu entry of its own.
//! - **A Windows installer**, on Linux, is handed to what sets any Windows program
//!   up to run through Proton (`winrun`).
//! - **Anywhere else** the installer is opened, as it would be from GOG's website.
//!
//! **Extra content** the person owns (GOG's DLC) is an installer of the same kind,
//! holding only its own files. It goes into the game it is for, which has to be
//! here already: laid over the game's folder on Linux, run in the game's own
//! Windows where the game runs through Proton. The game stays what is started and
//! what is removed; removing the game removes what was added to it.
//!
//! The installer's files stay in the downloads folder, under `GOG/<game's number>/`:
//! keeping them is what GOG sells, and a second install needs no second download.
//!
//! [Run for real on Arch on 2026-12-04, with a real account: a small game for Linux
//! (a DOS game in GOG's own DOSBox) was fetched, checked, unpacked and started. Two
//! things only the real installer showed: the listing's sizes are rounded, and the
//! zip holds links. Then a game for Windows, also a DOS game: set up through Proton
//! and started as the file it brings about itself says. On 2026-12-05 a game for
//! Windows in three files, 5 GB: fetched, each file checked, and set up. Whether it
//! then plays was not looked at.]

use super::carried::{carry_over, is_there, step, Brought, Carried, Version};
use super::{Dirs, Outcome};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::model::{AppId, Asset, SourceKind};
use crumpet_fetch_accounts::gog_account;
// How a game's installer is named, which finding needs too, lives with GOG's titles.
pub use crumpet_fetch::gog_titles::{game_of, name_of, name_of_add_on, parts_of};
use std::path::{Path, PathBuf};

/// The folder a game unpacked from a Linux installer lives in, if `program` is inside
/// one: removing the game is removing that folder.
pub fn folder_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    let games = dirs.applications.join("GOG");
    let inside = program.strip_prefix(&games).ok()?;
    let first = inside.components().next()?;
    (inside.components().count() > 1).then(|| games.join(first))
}

/// The game a finished install put extra content into, as the library names it
/// (`gog:1854689188`): for the library's entry, so that the content leaves with its
/// game. Nothing where the installer was only saved or opened: nothing was put
/// anywhere by the store then.
pub fn put_into(asset_url: &str, outcome: &Outcome) -> Option<String> {
    let game = game_of(asset_url).filter(|_| outcome.file.is_none())?;
    Some(crumpet_fetch::model::AppId::new(crumpet_fetch::model::SourceKind::Gog, game.to_string()).to_string())
}

/// Fetch one of what comes with a game the person owns (see `gog_account::Extra`)
/// into their downloads, beside its installers, each file checked where GOG keeps a
/// sum for it (see `gog_account::fetch_extra`), and show where it is. Nothing is
/// installed. Asked for with the account's working key (`access`). Each in a folder
/// of its own, by GOG's number for it: two never take each other's files.
#[allow(clippy::too_many_arguments)]
pub fn save_extra(
    http: &dyn Http,
    dirs: &Dirs,
    game: u64,
    extra: u64,
    access: &str,
    open: &dyn Fn(&Path) -> Result<()>,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    let all = gog_account::extras(game, &http.get(&gog_account::product_url(game))?)?;
    let extra = all
        .into_iter()
        .find(|one| one.id == extra)
        .ok_or_else(|| Error::NotFound("GOG no longer lists that for this game.".into()))?;
    let kept = dirs.downloads.join("GOG").join(game.to_string()).join("Extras").join(extra.id.to_string()); // (not shown)
    let files = gog_account::Installer {
        os: String::new(),
        language: String::new(),
        version: None,
        total_size: extra.total_size,
        files: extra.files,
    };
    gog_account::fetch_extra(http, game, &files, access, &kept, progress)?;
    let _ = open(&kept);
    Ok(kept)
}

/// Fetch the installer and set the game up. See the module's own words.
pub fn carry_out(
    http: &dyn Http,
    dirs: &Dirs,
    asset: &Asset,
    open: &dyn Fn(&Path) -> Result<()>,
    accepted: &[String],
    only_saved: bool,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    let (id, os) =
        parts_of(&asset.url).ok_or_else(|| Error::Unsupported("That is not a game from a GOG library.".to_string()))?;
    let access = gog_account::lent().ok_or_else(crate::said::sign_in_to_gog)?;
    if os == "windows" && !only_saved && cfg!(target_os = "linux") && crate::winrun::lacks_python(dirs) {
        return Err(crate::said::windows_needs_python()); // Before many gigabytes, not after.
    }
    // Extra content goes into the game it is for, which has to be here already:
    // said before anything is fetched, not after.
    let game = game_of(&asset.url);
    let linux_game = |game: u64| dirs.applications.join("GOG").join(game.to_string());
    let windows_game = |game: u64| crate::winrun::folder_for(dirs, &name_of(game, "windows"));
    if let (Some(game), false, true) = (game, only_saved, cfg!(target_os = "linux")) {
        let for_linux = linux_game(game).join("start.sh").is_file();
        let for_windows = crate::winrun::is_set_up(&windows_game(game));
        let (here, other) = match os {
            "linux" => (for_linux, for_windows),
            "windows" => (for_windows, for_linux),
            _ => (true, false),
        };
        if !here && other {
            return Err(crate::said::for_the_other_build(os == "windows"));
        }
        if !here {
            let game = AppId::new(SourceKind::Gog, game.to_string());
            return Err(crate::said::needs_game(Some((game, os))));
        }
    }
    let all = gog_account::installers(id, &http.get(&gog_account::product_url(id))?)?;
    let of_os = || all.iter().filter(|installer| installer.os == os);
    let installer = of_os()
        .find(|installer| installer.language == "en")
        .or_else(|| of_os().next())
        .ok_or_else(|| Error::Unsupported("GOG has no installer of this game for that system.".to_string()))?;
    let kept = dirs.downloads.join("GOG").join(id.to_string());
    super::journal::note(format!("Fetching the installer from GOG ({} files).", installer.files.len()));
    let gog_account::Fetched { files, checked } = gog_account::fetch(http, id, installer, &access, &kept, progress)?;
    let first = files.first().ok_or_else(|| Error::Unsupported("GOG's installer has no files.".to_string()))?;
    super::journal::note(match checked {
        true => "Each file is as GOG says it should be.", // (not shown)
        false => "GOG gave no sum to check it by.",       // (not shown)
    });
    // (Not checked, it is told as any other install's is: "Checksum verified. Installed.")
    let verified = "";
    // A game for another system than this one: its installer is what was asked for,
    // to be carried somewhere else. Shown where it was put; nothing is run.
    if only_saved {
        let _ = open(&kept);
        return Ok(Outcome {
            message: match checked {
                true => format!("Checked against what GOG says it should be. Saved to {}", kept.display()),
                false => format!("{verified}Saved to {}", kept.display()),
            },
            file: Some(first.clone()),
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }
    // Extra content: put where its own installer would put it, into the game. The
    // game stays what is started and what is removed: nothing new is in the menu.
    if let (Some(game), true) = (game, cfg!(target_os = "linux") && matches!(os, "linux" | "windows")) {
        match os {
            "linux" => unpack_over(first, &linux_game(game), progress)?,
            // Its work is there to be seen once it has written what it says of
            // itself beside the game's own such file, as each of them does.
            _ => {
                crate::winrun::add_to(dirs, &windows_game(game), first, &|prefix| says_of_itself(prefix, id), progress)?
            }
        }
        return Ok(Outcome {
            message: match checked {
                true => "Fetched from GOG, checked, and added to the game it is for.".to_string(),
                false => format!("{verified}Installed."),
            },
            file: None,
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }
    if os == "linux" && cfg!(target_os = "linux") {
        let into = dirs.applications.join("GOG").join(id.to_string());
        let unpacked = unpack(first, &into, progress)?;
        return Ok(Outcome {
            message: match checked {
                true => unpacked.kept.said("Fetched from GOG, checked, and unpacked into your Applications folder."),
                false => unpacked.kept.said(&format!("{verified}Installed to {}.", into.display())),
            },
            file: Some(unpacked.start),
            store_managed: true,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }
    if os == "windows" && cfg!(target_os = "linux") {
        let mut launcher = crate::winrun::install(http, dirs, &asset.url, first, accepted, progress)?;
        let folder = crate::winrun::folder_for(dirs, &asset.url);
        // Which game it is to the fixes Proton shares with Lutris and Heroic, where
        // their database knows it by GOG's number: it then runs with what people
        // have already worked out for it. Not known there, it runs as any program
        // does. With the database out of reach nothing is changed: a game known at
        // an earlier install stays known. None of this can fail an install that is
        // otherwise done.
        super::journal::note("Asking the umu database whether it knows this game.");
        let store = "gog"; // (not shown)
        match crate::umu::lookup(http, store, &id.to_string()) {
            Ok(known) => {
                if let Some(game) = &known {
                    super::journal::note(format!("The umu database knows it as {game}: Proton's fixes for it apply."));
                }
                if let Err(e) = crate::winrun::set_game(&folder, known.as_deref().map(|game| (game, store))) {
                    super::journal::note(format!("That could not be written down: {e}"));
                }
            }
            Err(e) => super::journal::note(format!("The umu database did not answer: {e}")),
        }
        // The game says itself how it is started (which program, told what, from
        // which folder): that, over a guess from what the installer left behind.
        if let (Some(task), Some(runner)) = (play_task(&folder.join("prefix"), id), crate::winrun::find_runner(dirs)) {
            super::journal::note("Started the way the game itself says it is."); // (not shown)
            launcher =
                crate::winrun::write_launcher_from(&folder, &runner, &task.program, &task.arguments, Some(&task.from))?;
        }
        return Ok(Outcome {
            message: match checked {
                true => "Fetched from GOG, checked, and set up to run through Proton.".to_string(),
                false => format!("{verified}Set up to run through Proton."),
            },
            file: Some(launcher),
            store_managed: true,
            flatpak_app: None,
            package: None,
            source: None,
        });
    }
    if let Some(why) = super::signature::refused(super::signature::of(first).as_ref(), checked) {
        let _ = std::fs::remove_file(first);
        return Err(Error::Unsupported(why.to_string()));
    }
    open(first)?;
    Ok(Outcome {
        message: match checked {
            true => "Fetched from GOG and checked. Its installer is open: follow it to finish.".to_string(),
            false => format!("{verified}Opened {} with your system installer", first.display()),
        },
        file: Some(first.clone()),
        store_managed: false,
        flatpak_app: None,
        package: None,
        source: None,
    })
}

/// Has something GOG installed (a game, or extra content for one) left the file in
/// which it says what it is, in one of the folders GOG's installers put games in?
fn says_of_itself(prefix: &Path, id: u64) -> bool {
    let games = prefix.join("drive_c").join("GOG Games"); // (not shown)
    std::fs::read_dir(games)
        .map(|folders| folders.flatten().any(|folder| folder.path().join(format!("goggame-{id}.info")).is_file()))
        .unwrap_or(false)
}

/// How a game set up by GOG's Windows installer is started.
#[derive(Debug, PartialEq)]
pub struct PlayTask {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    /// The folder it is started from.
    pub from: PathBuf,
}

/// A path a game's maker wrote down, in the game's folder and as it is spelled on disk.
/// Written the Windows way, with backslashes; plain names only, so that it stays in the
/// folder.
pub(crate) fn spelled_inside(folder: &Path, said: &str) -> Option<PathBuf> {
    let mut path = folder.to_path_buf();
    for part in said.split(['\\', '/']).filter(|part| !part.is_empty()) {
        if part == "." || part == ".." || part.contains(':') {
            return None;
        }
        // Windows does not tell capitals from small letters, and these files are written
        // by people who never had to. [GOG's first real one says `dosbox.exe` of a file
        // that is `DOSBox.exe`.] (Looked up in the folder even where the file system
        // would find it anyway, so that the answer is the same on every system.)
        let names: Vec<String> = std::fs::read_dir(&path)
            .ok()?
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        let spelled = names
            .iter()
            .find(|name| name.as_str() == part)
            .or_else(|| names.iter().find(|name| name.eq_ignore_ascii_case(part)))?
            .clone();
        path.push(spelled);
    }
    Some(path)
}

/// What starts the game, as the game says it: every installer from GOG leaves a
/// `goggame-<id>.info` in the game's folder, naming its "play tasks", one of them the
/// main one, with the program, what it is told, and the folder to start it from. A
/// DOS game is started as GOG's own DOSBox told which settings to read, and nothing
/// but this file says which.
///
/// Only a program inside the game's own folder is taken: the file is the game's word,
/// not GOG's, and is not followed anywhere else.
/// [Read from one real game, Tyrian 2000, on 2026-12-04.]
pub fn play_task(prefix: &Path, id: u64) -> Option<PlayTask> {
    let games = prefix.join("drive_c").join("GOG Games"); // (not shown)
    let game = std::fs::read_dir(&games)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|folder| folder.join(format!("goggame-{id}.info")).is_file())?;
    use std::io::Read;
    let info = std::fs::File::open(game.join(format!("goggame-{id}.info"))).ok()?;
    let mut text = String::new();
    info.take(1024 * 1024).read_to_string(&mut text).ok()?;
    let info: serde_json::Value = serde_json::from_str(&text).ok()?;
    let task = info["playTasks"]
        .as_array()?
        .iter()
        .find(|task| task["isPrimary"].as_bool() == Some(true) && task["type"].as_str() == Some("FileTask"))?;
    let inside = |said: &str| spelled_inside(&game, said);
    let program = inside(task["path"].as_str()?).filter(|program| program.is_file())?;
    let from = match task["workingDir"].as_str().filter(|said| !said.is_empty()) {
        Some(said) => inside(said).filter(|folder| folder.is_dir())?,
        None => program.parent()?.to_path_buf(),
    };
    Some(PlayTask { program, arguments: words_of(task["arguments"].as_str().unwrap_or_default()), from })
}

/// What a Windows program is told, as words: split at spaces, with what is inside
/// double quotes kept together and the quotes taken off.
pub(crate) fn words_of(said: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut any) = (false, false);
    let mut letters = said.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            // Backslashes mean something only before a quote, as Windows reads them:
            // each two are one, and an odd one left makes the quote a quote said, not
            // one that opens or closes.
            '\\' => {
                let mut slashes = 1;
                while letters.next_if_eq(&'\\').is_some() {
                    slashes += 1;
                }
                if letters.peek() == Some(&'"') {
                    word.extend(std::iter::repeat_n('\\', slashes / 2));
                    if slashes % 2 == 1 {
                        letters.next();
                        word.push('"');
                    }
                } else {
                    word.extend(std::iter::repeat_n('\\', slashes));
                }
            }
            '"' => {
                quoted = !quoted;
                any = true;
            }
            ' ' | '\t' if !quoted => {
                if any || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                any = false;
            }
            c => word.push(c),
        }
    }
    if any || !word.is_empty() {
        words.push(word);
    }
    words
}

/// Does a link at `at` (a place inside the game's folder, from its top) pointing to
/// `to` end up at something inside that folder? A link that is absolute, or climbs out
/// with `..`, does not, and is not made: followed later, it would read or write
/// somewhere that is not the game's.
pub(super) fn stays_inside(at: &Path, to: &Path) -> bool {
    use std::path::Component;
    if to.as_os_str().is_empty() {
        return false;
    }
    let mut depth = at.parent().map_or(0, |parent| parent.components().count()) as i64;
    for part in to.components() {
        match part {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => depth -= 1,
            Component::RootDir | Component::Prefix(_) => return false,
        }
        if depth < 0 {
            return false;
        }
    }
    true
}

/// The most a game may unpack to, and the most files it may hold: a zip can claim to
/// hold far more than it does, and one that does is not a game.
pub(super) const MOST_BYTES: u64 = 400 * 1024 * 1024 * 1024;
pub(super) const MOST_FILES: usize = 2_000_000;

fn not_one() -> Error {
    Error::Unsupported("This is not one of GOG's installers for Linux.".to_string())
}

/// Take what a Linux installer holds for the game's folder out into `fresh`, a folder
/// made anew for it, and say what files that were. Nothing is left there if it could not
/// all be taken out.
fn take_out(installer: &Path, fresh: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<Brought> {
    use std::io::{Read, Write};
    let mut zip = zip::ZipArchive::new(std::fs::File::open(installer)?).map_err(|_| not_one())?;
    if zip.len() > MOST_FILES {
        return Err(not_one());
    }
    let _ = std::fs::remove_dir_all(fresh);
    std::fs::create_dir_all(fresh)?;
    // Links are made last, when every file is in its place: see below.
    let mut links: Vec<(PathBuf, String)> = Vec::new();
    let mut brought = Brought::default();
    let mut done = (|| -> Result<()> {
        let mut written = 0u64;
        let mut piece = vec![0u8; 1024 * 1024];
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).map_err(|_| not_one())?;
            // A name that stays inside the folder, as the library itself checks it.
            let Some(name) = entry.enclosed_name() else { continue };
            let Ok(inside) = name.strip_prefix("data/noarch") else { continue };
            if inside.as_os_str().is_empty() {
                continue;
            }
            let dest = fresh.join(inside);
            if entry.is_dir() {
                std::fs::create_dir_all(&dest)?;
                continue;
            }
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mode = entry.unix_mode();
            // A link (these installers name a library by several names, each a link
            // to the one file) is noted, and made once every file is written.
            // [Written as a small file holding where it points, as it first was, the
            // first real game would not start: "file too short".]
            if mode.is_some_and(|mode| mode & 0o170000 == 0o120000) {
                let mut to = String::new();
                entry.by_ref().take(4096).read_to_string(&mut to).map_err(|_| not_one())?;
                if stays_inside(inside, Path::new(&to)) && links.len() < MOST_LINKS {
                    links.push((dest, to));
                }
                continue;
            }
            let mut out = std::fs::File::create(&dest)?;
            loop {
                let read = entry.read(&mut piece).map_err(|_| not_one())?;
                if read == 0 {
                    break;
                }
                written += read as u64;
                if written > MOST_BYTES {
                    return Err(not_one());
                }
                out.write_all(&piece[..read])?;
                if !progress(written, None) {
                    return Err(Error::Cancelled);
                }
            }
            #[cfg(unix)]
            if mode.is_some_and(|mode| mode & 0o111 != 0) {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))?;
            }
            #[cfg(not(unix))]
            let _ = mode;
            drop(out);
            // (Read to its end, it was checked against this.)
            brought.add(&dest, entry.crc32())?;
        }
        Ok(())
    })();
    if done.is_ok() {
        done = make_links(fresh, links);
    }
    if done.is_err() {
        let _ = std::fs::remove_dir_all(fresh);
    }
    done.map(|()| brought)
}

/// Take a piece of extra content out of its Linux installer and lay it over the game
/// it is for, as GOG's own installer of it does: each of its files goes where it
/// says, in place of one the game had by that name. What starts the game, and what
/// the game says of itself, stay the game's own.
///
/// [Run for real on Arch on 2026-12-05 with a real account: a skin for a game for
/// Linux, 11 MB. Its installer held six files, all under `docs/` and `game/`, and no
/// `start.sh` or `gameinfo` of its own: the game had exactly those six more
/// afterwards and nothing else was changed. Whether the game shows the skin was not
/// looked at.]
///
/// Stopped half way, the game has some of the content's files and not others:
/// adding it again makes it whole. Installing the game again keeps what was added
/// (see `carried`), unless the game itself has a file by the same name.
pub fn unpack_over(installer: &Path, game: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<()> {
    if !game.join("start.sh").is_file() {
        return Err(crate::said::needs_game(None));
    }
    let fresh = game.with_extension("adding");
    let brought = take_out(installer, &fresh, progress)?;
    for the_games_own in ["start.sh", "gameinfo"] {
        let _ = std::fs::remove_file(fresh.join(the_games_own));
    }
    // (Written before they are laid there: cut short between the two, none is taken for the
    // person's.)
    let laid = brought.join_list_of(game).map_err(Error::from).and_then(|()| lay_over(&fresh, game, game, 0));
    let _ = std::fs::remove_dir_all(&fresh);
    laid
}

/// Move everything in `from` into `onto`, folder by folder, in place of any file
/// there by the same name. Links are moved as links and never followed. A folder is
/// never removed to make room for a file: that would be the game's, or the person's.
///
/// Where the content has a folder and the game has a link by that name, the content
/// goes where the link leads, as it would with GOG's own installer, if that is a
/// folder inside the game. Anywhere else, nothing is written through it.
fn lay_over(from: &Path, onto: &Path, game: &Path, depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(not_one());
    }
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (source, dest) = (entry.path(), onto.join(entry.file_name()));
        let there = std::fs::symlink_metadata(&dest).ok();
        match (entry.file_type()?.is_dir(), there) {
            (true, Some(there)) if there.is_dir() => {
                lay_over(&source, &dest, game, depth + 1)?;
                continue;
            }
            (true, Some(there)) if there.file_type().is_symlink() => {
                let leads = std::fs::canonicalize(&dest).ok().filter(|to| to.is_dir());
                let inside = std::fs::canonicalize(game).ok().zip(leads).filter(|(game, to)| to.starts_with(game));
                let Some((_, to)) = inside else { return Err(not_one()) };
                lay_over(&source, &to, game, depth + 1)?;
                continue;
            }
            (false, Some(there)) if there.is_dir() => {
                return Err(Error::Unsupported(format!(
                    "The game has a folder where this content has a file: {}",
                    dest.display()
                )));
            }
            (_, Some(_)) => std::fs::remove_file(&dest)?,
            (_, None) => {}
        }
        std::fs::rename(&source, &dest)?;
    }
    Ok(())
}

/// A game taken out of a Linux installer.
#[derive(Debug)]
pub struct Unpacked {
    /// What starts it.
    pub start: PathBuf,
    pub kept: Kept,
}

/// Take the game out of a Linux installer into `into`, and say what starts it. What
/// was there from an earlier install is replaced, once the new one is whole.
pub fn unpack(installer: &Path, into: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<Unpacked> {
    // Unpacked beside where it will live, and moved there whole: stopped half way,
    // the game that was there before is still there.
    let fresh = into.with_extension("unpacking");
    let done = take_out(installer, &fresh, progress);
    // What starts it is a file of the game's own, not a link to one.
    let start = fresh.join("start.sh");
    let whole = done.and_then(|brought| match std::fs::symlink_metadata(&start).is_ok_and(|start| start.is_file()) {
        true => Ok(brought),
        false => Err(not_one()),
    });
    let brought = match whole {
        Ok(brought) => brought,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&fresh);
            return Err(e);
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = std::fs::set_permissions(&start, std::fs::Permissions::from_mode(0o755)) {
            let _ = std::fs::remove_dir_all(&fresh);
            return Err(e.into());
        }
    }
    let kept = put_in_place(&fresh, into, brought, &|_| Some(PathBuf::from("start.sh")))?;
    Ok(Unpacked { start: into.join("start.sh"), kept })
}

/// What putting a newer version in place found of the person's that is not where the game
/// reads it.
#[derive(Debug, Default)]
pub struct Kept {
    /// Folders with something in them that could not be moved into the new version.
    pub left: Vec<PathBuf>,
    /// The other one of two that had the same name, by where it is.
    pub beside: Vec<PathBuf>,
}

impl Kept {
    /// `message`, and in a line more where to find it, if there is something.
    pub(super) fn said(&self, message: &str) -> String {
        let mut said = message.to_string();
        if !self.left.is_empty() {
            let folders: Vec<String> = self.left.iter().map(|folder| folder.display().to_string()).collect();
            said =
                format!("{said} Not everything you saved could be moved: the rest is still in {}.", folders.join(", "));
        }
        match self.beside.as_slice() {
            [] => said,
            [one] => {
                format!("{said} Two versions of something you saved were kept: the other one is {}.", one.display())
            }
            [one, ..] => format!(
                "{said} Two versions of {} things you saved were kept: the other ones are beside them, like {}.",
                self.beside.len(),
                one.display()
            ),
        }
    }
}

/// Put a game that was unpacked whole into `fresh` where it lives, `into`, in place of the
/// one an earlier install left there. Where that fails, `fresh` is gone and what was there is
/// there still.
///
/// What the person has in the old folder (saved games, settings a game keeps beside itself)
/// goes with them into the new one: see `carried`. `brought` is what came in `fresh`, and
/// `starts` says which program in a version's folder starts it, by its place there.
/// [Whether GOG's games keep saves there was not looked into: some surely do.]
///
/// The new one is put in place first and the old one's own things moved in after, so that at
/// no moment are they anywhere but in one of the two folders. The old one is `<into>.replaced`
/// until all of them are out of it, and `<into>.finished` once it may be deleted, so that one
/// deleted half way is never read again.
pub(super) fn put_in_place(
    fresh: &Path,
    into: &Path,
    brought: Brought,
    starts: &dyn Fn(&Path) -> Option<PathBuf>,
) -> Result<Kept> {
    let coming = starts(fresh);
    let (old, finished) = (into.with_extension("replaced"), into.with_extension("finished"));
    let mut kept = Kept::default();
    let delete = |old: &Path| {
        // (A link to a folder on another disk is deleted, and not what it leads to.)
        let gone = std::fs::rename(old, &finished).is_ok();
        step();
        let _ = std::fs::remove_dir_all(if gone { &finished } else { old });
    };
    let mut keep = |carried: Carried| {
        kept.beside.extend(carried.beside);
        !carried.left
    };
    let placed = (|| -> Result<()> {
        if in_use(into) {
            return Err(crate::said::close_the_game_first());
        }
        if let Some(parent) = into.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let _ = std::fs::remove_dir_all(&finished);
        // Left from a time this was cut short. With no game in its place, it is the
        // game: put back first. Beside one, what is in it is still the person's.
        if is_there(&old) && !is_there(into) {
            std::fs::rename(&old, into)?;
            step();
        }
        if is_there(&old) {
            let (was, is) = (starts(&old), starts(into));
            if keep(carry_over(Version::of(&old, was), Version::of(into, is))) {
                delete(&old);
            }
            // What cannot be moved at a second try either stays, under a name nothing uses
            // again: it is no reason never to update the game.
            if is_there(&old) {
                let names = (1..1000).map(|number: u32| into.with_extension(format!("kept-{number}"))); // (not shown)
                let aside = names.into_iter().find(|aside| !is_there(aside)).unwrap_or_else(|| old.clone());
                std::fs::rename(&old, &aside)?;
                step();
                kept.left.push(aside);
            }
        }
        // In the new one's folder before that is in its place: from then on the person may play.
        brought.write_with(into, fresh)?;
        step();
        let was_there = is_there(into);
        let was = starts(into).filter(|_| was_there);
        if was_there {
            std::fs::rename(into, &old)?;
            step();
        }
        if let Err(e) = std::fs::rename(fresh, into) {
            // The game that was there is put back as it was.
            if was_there {
                let _ = std::fs::rename(&old, into);
            }
            return Err(e.into());
        }
        step();
        // Deleted only once everything of the person's is out of it: what could not
        // be moved stays where it is, for the next install to try again.
        if was_there {
            match keep(carry_over(Version::of(&old, was), Version::of(into, coming))) {
                true => delete(&old),
                false => kept.left.push(old.clone()),
            }
        }
        Ok(())
    })();
    for path in kept.left.iter().chain(&kept.beside) {
        super::journal::note(format!("Kept from the version before: {}", path.display()));
        // (not shown)
    }
    if let Err(e) = placed {
        let _ = std::fs::remove_dir_all(fresh);
        return Err(e);
    }
    Ok(kept)
}

/// Is a program running that is in this folder, that was started from it, or that was told to run
/// something in it, as Proton is? Its files are not to be taken away under it: what it saves
/// after that is saved into the folder that goes.
/// (Asked of Linux alone. Windows itself does not let such a folder be moved.)
pub(super) fn in_use(folder: &Path) -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let named = folder;
    let Ok(folder) = std::fs::canonicalize(folder) else { return false };
    let within = |at: &Path| at.starts_with(&folder) || at.starts_with(named);
    let told = |process: &Path| {
        let words = std::fs::read(process.join("cmdline")).unwrap_or_default(); // (not shown)
        words.split(|byte| *byte == 0).any(|word| within(Path::new(&*String::from_utf8_lossy(word))))
    };
    let own = std::process::id().to_string();
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|process| {
        let name = process.file_name();
        let is_one = name.to_str().is_some_and(|name| name != own && name.bytes().all(|b| b.is_ascii_digit()));
        // (Another person's programs do not say, and have no business in this folder.)
        is_one
            && (["exe", "cwd"] // (not shown)
                .iter()
                .any(|what| std::fs::read_link(process.path().join(what)).is_ok_and(|at| within(&at)))
                || told(&process.path()))
    })
}

/// The most links a game is given: far more than any has.
pub(super) const MOST_LINKS: usize = 100_000;

/// Make the links an installer holds, each only where it leads to something that is
/// really inside the game's folder.
///
/// Reading where a link says it points is not enough to know that: `x -> .` and then
/// `y -> x/..` both read as staying inside, and together lead out, so that a file
/// written "into `y`" would land outside. So no link exists while files are written,
/// and each is then made only if the place it leads to, followed to its end on disk
/// through the links already made, is there and is inside. A link to a link not made
/// yet waits for another round; one that leads nowhere, or out, is never made.
#[cfg(unix)]
pub(super) fn make_links(fresh: &Path, mut links: Vec<(PathBuf, String)>) -> Result<()> {
    let top = std::fs::canonicalize(fresh)?;
    loop {
        let before = links.len();
        let mut waiting = Vec::new();
        for (dest, to) in links {
            // Something else took its name, or its own folder is not inside.
            let Some(folder) = dest.parent().and_then(|parent| std::fs::canonicalize(parent).ok()) else { continue };
            if !folder.starts_with(&top) || std::fs::symlink_metadata(&dest).is_ok() {
                continue;
            }
            // Followed a step at a time: every place on the way is inside too. (One
            // that went up and out and came back in by the folder's own name would
            // end inside today, and somewhere else once the folder has its real name.)
            let mut way = folder.clone();
            let mut ends = Some(true);
            for part in Path::new(&to).components() {
                way.push(part);
                match std::fs::canonicalize(&way) {
                    Ok(here) if here.starts_with(&top) => way = here,
                    Ok(_) => ends = Some(false),
                    Err(_) => ends = None,
                }
                if ends != Some(true) {
                    break;
                }
            }
            match ends {
                Some(true) => std::os::unix::fs::symlink(&to, &dest)?,
                Some(false) => {}
                None => waiting.push((dest, to)),
            }
        }
        if waiting.is_empty() || waiting.len() == before {
            return Ok(());
        }
        links = waiting;
    }
}

/// Where links are not a thing every program can make (Windows), none is made: a
/// Linux game is not unpacked there in any case.
#[cfg(not(unix))]
pub(super) fn make_links(_fresh: &Path, _links: Vec<(PathBuf, String)>) -> Result<()> {
    Ok(())
}
