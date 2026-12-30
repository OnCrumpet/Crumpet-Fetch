//! Games that are a folder and not a file: those of the PlayStation 3 and the Wii U as
//! they are on the console, and those of MS-DOS and ScummVM as they were installed.

use super::{ending, plain, read_name, system, System};
use std::path::{Path, PathBuf};

/// The most read of a file that says what a game is called.
const SHORT: u64 = 1 << 20;

/// What a program of MS-DOS ends in.
pub(super) const PROGRAMS: [&str; 3] = ["exe", "com", "bat"]; // (not shown)

/// A game that is a whole folder: what is kept of it.
pub(super) struct Whole {
    pub path: PathBuf,
    pub system: &'static System,
    pub name: String,
}

/// Is this folder a game? `holder` is the system the folder it lies in is for. One that holds
/// several, with something beside them, is none: a menu, or what a desktop leaves everywhere.
pub(super) fn whole(folder: &Path, holder: Option<&'static System>) -> Option<Whole> {
    let found = |key: &str, path: &Path, said: Option<String>| {
        let called = || read_name(&folder.file_name().unwrap_or_default().to_string_lossy()).0;
        Some(Whole { path: path.to_path_buf(), system: system(key)?, name: said.unwrap_or_else(called) })
    };
    if starts_ps3(folder).is_some() {
        let said = ["PS3_GAME/PARAM.SFO", "PARAM.SFO"].iter().find_map(|file| title(&short(&folder.join(file))?)); // (not shown)
        return found("ps3", folder, said);
    }
    if starts_wiiu(folder).is_some() && folder.join("meta/meta.xml").is_file() {
        let said = short(&folder.join("meta/meta.xml")).and_then(|text| long_name(&String::from_utf8_lossy(&text)));
        return found("wiiu", folder, said);
    }
    match holder?.key {
        // (With a file that holds its short word, as other launchers write one: that is what
        // is started, and RetroArch's ScummVM takes it as well.)
        "scummvm" => {
            let files = files(folder);
            let named = files.iter().find(|file| system("scummvm").is_some_and(|system| system.takes(&ending(file))));
            let path = named.map_or(folder, PathBuf::as_path);
            let one = !files.is_empty() && (named.is_some() || !several_scummvm(folder, &files));
            one.then(|| found("scummvm", path, None)).flatten()
        }
        "dos" => {
            let one = !programs(folder).is_empty() && !several_dos(folder);
            one.then(|| found("dos", folder, None)).flatten()
        }
        _ => None,
    }
}

/// How many folders in one are looked into, for whether each is a game by itself.
const INNER: usize = 200;

/// Do the folders in this one hold games of their own, for all that there are programs beside
/// them? Not where one of those is called as the folder is, which makes it the game. Else one
/// inner folder with a program of its own name says so, or two with a plain one: a game too
/// has folders with a program in them.
fn several_dos(folder: &Path) -> bool {
    if starts_dos(folder).is_some_and(|program| is_called_as(&program, folder)) {
        return false;
    }
    let inner = super::folders_in(folder);
    let mut plain = inner.iter().take(INNER).filter_map(|inner| Some((inner, starts_dos(inner)?)));
    let mut before = false;
    plain.any(|(inner, program)| std::mem::replace(&mut before, true) || is_called_as(&program, inner))
}

/// The same for ScummVM, of whose games nothing but their files is known. One that has its
/// short word written in it is a game by itself. Else there are two folders with files, and
/// nothing beside them (`files`) that a game could be made of.
fn several_scummvm(folder: &Path, files: &[PathBuf]) -> bool {
    /// What lies about in any folder.
    const NO_GAMES: [&str; 14] =
        ["ini", "txt", "nfo", "diz", "md", "pdf", "htm", "html", "url", "jpg", "jpeg", "png", "db", "ico"]; // (not shown)
    let inner = super::folders_in(folder);
    let inner: Vec<Vec<PathBuf>> = inner.iter().take(INNER).map(|inner| self::files(inner)).collect();
    let word = |file: &PathBuf| system("scummvm").is_some_and(|system| system.takes(&ending(file)));
    inner.iter().any(|files| files.iter().any(word))
        || inner.iter().filter(|files| !files.is_empty()).count() > 1
            && files.iter().all(|file| NO_GAMES.contains(&ending(file).as_str()))
}

/// The files in a folder, by name, but those the system hides.
fn files(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten().take(10_000);
    let shown = entries.filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'));
    let mut files: Vec<PathBuf> = shown.map(|entry| entry.path()).filter(|path| path.is_file()).collect();
    files.sort();
    files
}

/// The programs of an MS-DOS game that could start it. None where what is there is for
/// Windows: people keep those games in a folder called "pc" too.
pub(super) fn programs(folder: &Path) -> Vec<PathBuf> {
    let programs = files(folder).into_iter().filter(|file| PROGRAMS.contains(&ending(file).as_str()));
    let (windows, dos): (Vec<_>, Vec<_>) = programs.partition(|file| ending(file) == "exe" && for_windows(file));
    // (A .bat beside a program for Windows starts that.)
    match !windows.is_empty() && dos.iter().all(|file| ending(file) == "bat") {
        true => Vec::new(),
        false => dos,
    }
}

/// Is this `.exe` for Windows? It begins as one for MS-DOS does, and that says where the
/// header for Windows is. (The other kinds there are, `LE` and `LX`, are of MS-DOS games
/// that use all of the memory.)
pub(super) fn for_windows(file: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let read = || -> std::io::Result<[u8; 2]> {
        let mut file = std::fs::File::open(file)?;
        let (mut begins, mut at, mut kind) = ([0; 2], [0; 4], [0; 2]);
        file.read_exact(&mut begins)?;
        if begins != *b"MZ" {
            return Ok(kind);
        }
        file.seek(SeekFrom::Start(0x3c))?;
        file.read_exact(&mut at)?;
        file.seek(SeekFrom::Start(u32::from_le_bytes(at).into()))?;
        file.read_exact(&mut kind)?;
        Ok(kind)
    };
    read().is_ok_and(|kind| kind == *b"PE" || kind == *b"NE")
}

fn word(file: &Path) -> String {
    plain(&file.file_stem().unwrap_or_default().to_string_lossy())
}

/// Is a program called as its folder is? (A file's name had eight letters then: "lanternk" for
/// Lantern Keeper, or its first letters alone: "lk".)
fn is_called_as(program: &Path, folder: &Path) -> bool {
    let word = word(program);
    let name = read_name(&folder.file_name().unwrap_or_default().to_string_lossy()).0;
    let called = plain(&name);
    let words = name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
    let letters: String = words.filter_map(|word| word.chars().next()).collect();
    let short = word.chars().count() > 1 && word == plain(&letters);
    word == called || short || (word.chars().count() == 8 && called.starts_with(&word))
}

/// The one of them that does: named as the folder is, or the only one that sets nothing
/// up. `None` where that is not plain, and the person has to say.
pub(super) fn starts_dos(folder: &Path) -> Option<PathBuf> {
    /// Programs beside a game that are not it.
    const OTHERS: [&str; 18] = [
        "setup", "install", "instal", "uninstal", "config", "setsound", "sound", "sndsetup", "readme", "help",
        "dos4gw", "cwsdpmi", "univbe", "uninst", "catalog", "order", "register", "vesa",
    ]; // (not shown)
    let programs = programs(folder);
    let games: Vec<&PathBuf> = programs.iter().filter(|file| !OTHERS.contains(&word(file).as_str())).collect();
    let same = |file: &&&PathBuf| is_called_as(file, folder);
    // Of GAME.BAT and GAME.EXE the first is what its makers meant to be typed.
    let by_kind = |file: &&&PathBuf| PROGRAMS.iter().rev().position(|kind| *kind == ending(file));
    let stems: std::collections::BTreeSet<String> = games.iter().map(|file| word(file)).collect();
    let named = games.iter().filter(same).min_by_key(by_kind);
    named.or_else(|| games.iter().filter(|_| stems.len() == 1).min_by_key(by_kind)).map(|file| file.to_path_buf())
}

/// What starts a PlayStation 3 game in its folder: from a disc, or as the console keeps
/// one it downloaded.
pub(super) fn starts_ps3(folder: &Path) -> Option<PathBuf> {
    let inside = ["PS3_GAME/USRDIR/EBOOT.BIN", "USRDIR/EBOOT.BIN"]; // (not shown)
    inside.iter().map(|file| folder.join(file)).find(|file| file.is_file())
}

/// And a Wii U one.
pub(super) fn starts_wiiu(folder: &Path) -> Option<PathBuf> {
    files(&folder.join("code")).into_iter().find(|file| ending(file) == "rpx")
}

fn short(file: &Path) -> Option<Vec<u8>> {
    (std::fs::metadata(file).ok()?.len() <= SHORT).then(|| std::fs::read(file).ok()).flatten()
}

/// The name in a PlayStation 3 game's `PARAM.SFO`: a list of keys, each with where its
/// value is (<https://www.psdevwiki.com/ps3/PARAM.SFO>).
fn title(file: &[u8]) -> Option<String> {
    let number = |at: usize, long: usize| -> Option<usize> {
        Some(file.get(at..at.checked_add(long)?)?.iter().rev().fold(0, |sum, byte| sum << 8 | usize::from(*byte)))
    };
    if !file.starts_with(b"\0PSF") {
        return None;
    }
    let (keys, values, many) = (number(8, 4)?, number(12, 4)?, number(16, 4)?);
    for one in 0..many.min(256) {
        let at = 20 + one * 16;
        let key = file.get(keys.checked_add(number(at, 2)?)?..)?;
        if key.starts_with(b"TITLE\0") {
            let start = values.checked_add(number(at + 12, 4)?)?;
            let value = file.get(start..start.checked_add(number(at + 4, 4)?)?)?;
            return tidy(&String::from_utf8_lossy(value.split(|byte| *byte == 0).next()?));
        }
    }
    None
}

/// The English name in a Wii U game's `meta.xml`.
fn long_name(text: &str) -> Option<String> {
    let rest = &text[text.find("<longname_en")?..];
    let said = rest[rest.find('>')? + 1..].split('<').next()?;
    let plain = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")];
    tidy(&plain.iter().fold(said.to_string(), |text, (written, meant)| text.replace(written, meant)))
}

/// On one line, without what cannot be seen; `None` where nothing is left.
fn tidy(name: &str) -> Option<String> {
    let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
    Some(name.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|name| !name.is_empty())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A `PARAM.SFO` that says these.
    pub(in crate::retro) fn sfo(said: &[(&str, &str)]) -> Vec<u8> {
        let (mut index, mut keys, mut values) = (Vec::new(), Vec::new(), Vec::new());
        for (key, value) in said {
            index.extend((keys.len() as u16).to_le_bytes());
            index.extend([4, 2]);
            index.extend((value.len() as u32 + 1).to_le_bytes());
            index.extend((value.len() as u32 + 1).to_le_bytes());
            index.extend((values.len() as u32).to_le_bytes());
            keys.extend(key.bytes().chain([0]));
            values.extend(value.bytes().chain([0]));
        }
        let mut whole = b"\0PSF\x01\x01\0\0".to_vec();
        let start = 20 + index.len() as u32;
        whole.extend(start.to_le_bytes());
        whole.extend((start + keys.len() as u32).to_le_bytes());
        whole.extend((said.len() as u32).to_le_bytes());
        whole.extend(index.into_iter().chain(keys).chain(values));
        whole
    }

    #[test]
    fn a_game_says_its_own_name() {
        let file = sfo(&[("CATEGORY", "DG"), ("TITLE", "Glasswing\nThe Long Way"), ("TITLE_ID", "BLUS00000")]);
        assert_eq!(title(&file).as_deref(), Some("Glasswing The Long Way"));
        assert_eq!(title(&sfo(&[("TITLE_ID", "BLUS00000")])), None);
        // Cut short, or no such file at all: nothing, and no fall.
        for long in 0..file.len() - 1 {
            title(&file[..long]);
        }
        let mut far = file.clone();
        far[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(title(&far), None);
        let text = "<menu><longname_en type=\"string\">Moss &amp; Kite\n2</longname_en></menu>";
        assert_eq!(long_name(text).as_deref(), Some("Moss & Kite 2"));
        assert_eq!(long_name("<longname_en"), None);
        assert_eq!(long_name("<longname_en></longname_en>"), None);
    }
}
