//! What the person has in a game's folder (saved games, settings a game keeps beside itself),
//! moved into the folder of the version that takes its place.
//!
//! A game mostly looks for these beside the program that starts it, and from one version to the
//! next that program may lie somewhere else: in a folder called after the version
//! ("Glasswing-1.0"), in no folder at all, one folder deeper. So the program's old folder is
//! paired with its new one, the folders around them with each other, and what lay in the one is
//! moved into the other.
//!
//! What a game came with is not told apart from what the person made, but by this: a file the
//! new version brings too, at the place it would be moved to or where it was, is the new one's.
//! Everything else is moved, and nothing is ever left behind in silence: where something else
//! has its name, it gets one of its own.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// What a Mac adds to an archive, beside what was put in.
fn macs(name: &str) -> bool {
    name.starts_with("._") || matches!(name, "__MACOSX" | ".DS_Store") // (not shown)
}

/// The one folder that all of a game is in, where it is: many an archive holds one folder and
/// nothing beside it, but for what a Mac adds.
pub(super) fn only_folder(of: &Path) -> Option<PathBuf> {
    let mut inside = std::fs::read_dir(of).ok()?.flatten().filter(|entry| !macs(&entry.file_name().to_string_lossy()));
    let only = inside.next().filter(|only| only.file_type().is_ok_and(|kind| kind.is_dir()))?;
    inside.next().is_none().then(|| only.path())
}

/// A game's folder, and the program in it that starts the game, by its place there, where that
/// is known.
pub(super) struct Version<'a> {
    pub folder: &'a Path,
    pub program: Option<PathBuf>,
}

impl Version<'_> {
    /// The folder its program is in, by its place in the game's. (Not through a link: what is
    /// moved there, or from there, would not be in the game's folder.)
    fn starts_in(&self) -> Option<PathBuf> {
        let program = self.program.as_deref()?;
        let inside = program.parent()?;
        let mut at = self.folder.to_path_buf();
        let real = inside.components().all(|part| {
            at.push(part);
            matches!(part, std::path::Component::Normal(_)) && is_folder(&at)
        });
        (real && self.folder.join(program).is_file()).then(|| inside.to_path_buf())
    }
}

/// A folder itself, not a link to one.
fn is_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|there| there.is_dir())
}

/// Move everything of the person's from the `old` version into the `new` one, which is in its
/// place. Says whether all that was to be moved was: where it was not, `old` still holds
/// something of theirs. What is left in it otherwise is what the new version brings too.
pub(super) fn carry_over(old: &Version, new: &Version) -> bool {
    let (from, to) = match (old.starts_in(), new.starts_in()) {
        (Some(from), Some(to)) => (from, to),
        _ => by_their_only_folders(old.folder, new.folder),
    };
    let mut moving = Moving { old: old.folder, new: new.folder, moved: HashSet::new() };
    let (mut all, mut done) = (true, None);
    for (from, to) in pairs(from, to) {
        all &= moving.folder(&from, &to, done.as_deref());
        done = Some(from);
    }
    all
}

/// The two folders to pair where what starts one of the versions is not known.
fn by_their_only_folders(old: &Path, new: &Path) -> (PathBuf, PathBuf) {
    let (mut from, mut to) = (PathBuf::new(), PathBuf::new());
    for _ in 0..3 {
        let (here, there) = (old.join(&from), new.join(&to));
        let one = only_folder(&here).and_then(|one| Some(PathBuf::from(one.file_name()?)));
        let other = only_folder(&there).and_then(|other| Some(PathBuf::from(other.file_name()?)));
        match (one, other) {
            (Some(one), Some(other)) => (from, to) = (from.join(one), to.join(other)),
            // One of the two was packed without such a folder.
            (Some(one), None) if !there.join(&one).is_dir() => return (from.join(one), to),
            (None, Some(other)) if !here.join(&other).is_dir() => return (from, to.join(other)),
            _ => break,
        }
    }
    (from, to)
}

/// `from` and `to`, and then each folder around `from`, up to the game's own, with the one of
/// the new version that is in its place.
fn pairs(mut from: PathBuf, mut to: PathBuf) -> Vec<(PathBuf, PathBuf)> {
    let mut pairs = vec![(from.clone(), to.clone())];
    // "Glasswing-1.0/bin" and "Glasswing-1.1/bin": the folders around them are the same too.
    while from.file_name().is_some() && from.file_name() == to.file_name() {
        from.pop();
        to.pop();
        pairs.push((from.clone(), to.clone()));
    }
    while from.pop() {
        let deep = from.components().count();
        pairs.push((from.clone(), to.components().take(deep).collect()));
    }
    pairs
}

struct Moving<'a> {
    old: &'a Path,
    new: &'a Path,
    /// What was moved into the new version, by its place there: the person's, not the game's.
    moved: HashSet<PathBuf>,
}

impl Moving<'_> {
    /// Move what is in the folder `from` of the old version into `to` of the new one, but for
    /// the folder `done`, which was gone through before. Links are moved as links, never followed.
    fn folder(&mut self, from: &Path, to: &Path, done: Option<&Path>) -> bool {
        let Ok(entries) = std::fs::read_dir(self.old.join(from)) else { return false };
        let mut all = true;
        for entry in entries {
            let Ok(entry) = entry else {
                all = false;
                continue;
            };
            let here = from.join(entry.file_name());
            let nobodys = from.as_os_str().is_empty() && macs(&entry.file_name().to_string_lossy());
            if nobodys || done == Some(here.as_path()) {
                continue;
            }
            all &= self.one(&here, &to.join(entry.file_name()));
        }
        all
    }

    fn one(&mut self, here: &Path, to: &Path) -> bool {
        let new = self.new;
        let there = |inside: &Path| std::fs::symlink_metadata(new.join(inside)).ok();
        // (Something moved before it is no part of the new version.)
        let brought = there(here).filter(|_| here != to && !self.is_moved(here)).map(|there| there.is_dir());
        match (is_folder(&self.old.join(here)), there(to)) {
            (true, Some(taken)) if taken.is_dir() => self.folder(here, to, None),
            // The new version has this folder where it was: only what it does not bring goes on.
            (true, None) if brought == Some(true) => {
                let made = std::fs::create_dir(self.new.join(to)).is_ok();
                let all = made && self.folder(here, to, None);
                // (It goes again where nothing came into it.)
                let _ = std::fs::remove_dir(self.new.join(to));
                all
            }
            (false, None) if brought == Some(false) => true,
            (_, None) => self.put(here, to.to_path_buf()),
            (false, Some(taken)) if !taken.is_dir() && !self.is_moved(to) => true,
            // Something else has its name: a file where it is a folder, or another of theirs.
            (_, Some(_)) => {
                let name = to.file_name().unwrap_or_default();
                let numbered = |number: u32| {
                    let mut name = name.to_os_string();
                    name.push(format!(" ({number})")); // (not shown)
                    to.with_file_name(name)
                };
                let free = (2..1000).map(numbered).find(|free| there(free).is_none());
                free.is_some_and(|free| self.put(here, free))
            }
        }
    }

    fn put(&mut self, here: &Path, to: PathBuf) -> bool {
        let put = std::fs::rename(self.old.join(here), self.new.join(&to)).is_ok();
        self.moved.insert(to);
        put
    }

    fn is_moved(&self, inside: &Path) -> bool {
        inside.ancestors().any(|part| self.moved.contains(part))
    }
}

#[cfg(test)]
mod tests;
