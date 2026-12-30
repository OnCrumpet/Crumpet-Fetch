//! What the person chose for their own games, for every Crumpet app on the device: the
//! folders the games are in, and what starts which.
//!
//! It is one small file beside the library (`own-games.json`), so that a folder chosen in
//! one app is there in the next. Two apps may be open at once: what one saves joins what
//! the other saved meanwhile ([`Kept::save_beside`]).

use crate::error::{Error, Result};
use crate::library::Opened;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// In the order they were chosen.
    pub folders: Vec<PathBuf>,
    /// The program chosen for a game (by its id's key: where it is) or, under the
    /// system's key, for all of a system's: an id of [`super::emulators::EMULATORS`], or
    /// [`super::starts::RETROARCH`].
    pub programs: BTreeMap<String, String>,
    /// Of a game that is a folder: which file in it starts it.
    pub files: BTreeMap<String, String>,
    /// The apps whose own list of folders was taken in.
    taken_from: BTreeSet<String>,
    /// When this list was begun, as a word for it. One that is begun anew, because the file
    /// was damaged or gone, is another: that it lacks a folder does not say that somebody
    /// removed it. 0 before it is first written down.
    begun: u64,
    /// What a newer version keeps here, handed on as it is.
    #[serde(flatten)]
    more: BTreeMap<String, serde_json::Value>,
}

impl Kept {
    /// Where it is kept, for a library kept at `library`.
    pub fn file(library: &Path) -> PathBuf {
        // (A demonstration's is its own, as its library is: `demo-library.json`.)
        let name = library.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        library.with_file_name(name.strip_suffix("library.json").unwrap_or_default().to_string() + "own-games.json")
    }

    /// What is chosen on this device, and what became of the file: one that cannot be
    /// read is no word that nothing was chosen, and a client says so.
    pub fn open(file: &Path) -> (Kept, Opened) {
        match crate::library::read::<Kept>(file) {
            Ok(Some(kept)) => (kept, Opened::Read),
            Ok(None) => (Kept::default(), Opened::Fresh),
            Err(told) => (Kept::default(), told),
        }
    }

    /// Choose a folder. `false` where it is there already, or has a name that cannot be
    /// written down.
    pub fn add(&mut self, folder: &Path) -> bool {
        let new = folder.to_str().is_some_and(|name| !name.is_empty()) && !self.folders.iter().any(|one| one == folder);
        if new {
            self.folders.push(folder.to_path_buf());
        }
        new
    }

    /// No longer look in a folder. Nothing in it is touched. Says whether it was there.
    pub fn remove(&mut self, folder: &Path) -> bool {
        let before = self.folders.len();
        self.folders.retain(|one| one != folder);
        self.folders.len() < before
    }

    /// Take in the list an app kept in its own settings before there was this one. Once
    /// for each `app` (a word it always uses): a folder removed here later does not come
    /// back with the next start. Says whether anything is to be saved.
    pub fn take_over(&mut self, app: &str, folders: &[PathBuf]) -> bool {
        if !self.taken_from.insert(app.to_string()) {
            return false;
        }
        for folder in folders {
            self.add(folder);
        }
        true
    }

    /// Choose what starts a game (`of` is its id's key), or every game of a system (its
    /// key); `None` leaves it to Crumpet again.
    pub fn choose(&mut self, of: &str, program: Option<&str>) {
        match program {
            Some(program) => self.programs.insert(of.to_string(), program.to_string()),
            None => self.programs.remove(of),
        };
    }

    /// Write it down, keeping what another app changed since `was`, which is the file as
    /// this app last read or wrote it. Afterwards this and `was` are both what the file
    /// holds. Says whether anything of another app's was taken in, for a client that
    /// shows the folders to look again. Fails, and writes nothing, where the file is there
    /// and cannot be read.
    pub fn save_beside(&mut self, file: &Path, was: &mut Kept) -> Result<bool> {
        if *self == *was && (file.exists() || *self == Kept::default()) {
            return Ok(false);
        }
        let _turn = crate::turn::Turn::wait(file);
        // (A damaged one is set aside, and what this app knows is written anew.)
        let theirs = match crate::library::read::<Kept>(file) {
            Ok(theirs) => theirs,
            Err(Opened::Unreadable(why)) => return Err(Error::Io(std::io::Error::other(why))),
            Err(_) => None,
        };
        if theirs.is_none() {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            self.begun = u64::try_from(now.as_nanos()).unwrap_or(u64::MAX);
        }
        let theirs = theirs.filter(|theirs| theirs != was);
        if let Some(theirs) = &theirs {
            *self = Kept::joined(was, self, theirs, theirs.begun == was.begun);
        }
        crate::library::write_private(file, serde_json::to_string_pretty(self)?.as_bytes())?;
        *was = self.clone();
        Ok(theirs.is_some())
    }

    /// Two apps began with `was`: what either added is there, what either removed is gone,
    /// and of one thing chosen in both, `mine` stands, the later word. Where `theirs` is not
    /// the `same_list`, but one begun anew, what it lacks was not removed there, and what
    /// `mine` still has of `was` is put back.
    fn joined(was: &Kept, mine: &Kept, theirs: &Kept, same_list: bool) -> Kept {
        fn map<T: Clone + PartialEq>(
            was: &BTreeMap<String, T>,
            mine: &BTreeMap<String, T>,
            theirs: &BTreeMap<String, T>,
            same_list: bool,
        ) -> BTreeMap<String, T> {
            let mut joined = theirs.clone();
            for key in was.keys().chain(mine.keys()) {
                match mine.get(key) {
                    Some(same) if !same_list && !theirs.contains_key(key) => {
                        joined.insert(key.clone(), same.clone());
                    }
                    same if same == was.get(key) => {}
                    Some(changed) => drop(joined.insert(key.clone(), changed.clone())),
                    None => drop(joined.remove(key)),
                }
            }
            joined
        }
        let mut folders = theirs.folders.clone();
        folders.retain(|folder| mine.folders.contains(folder) || !was.folders.contains(folder));
        for folder in &mine.folders {
            if (!same_list || !was.folders.contains(folder)) && !folders.contains(folder) {
                folders.push(folder.clone());
            }
        }
        Kept {
            folders,
            programs: map(&was.programs, &mine.programs, &theirs.programs, same_list),
            files: map(&was.files, &mine.files, &theirs.files, same_list),
            taken_from: mine.taken_from.union(&theirs.taken_from).cloned().collect(),
            begun: theirs.begun,
            more: map(&was.more, &mine.more, &theirs.more, same_list),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("crumpet-kept-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn two_apps_share_one_list_of_folders() {
        let here = folder("two");
        let file = Kept::file(&here.join("library.json"));
        assert_eq!(file, here.join("own-games.json"));
        assert_eq!(Kept::file(&here.join("demo-library.json")), here.join("demo-own-games.json"));
        let (mut one, told) = Kept::open(&file);
        assert_eq!(told, Opened::Fresh);
        let mut one_was = one.clone();
        assert!(!one.save_beside(&file, &mut one_was).unwrap() && !file.exists(), "nothing chosen yet");
        assert!(one.add(Path::new("/games/a")) && one.add(Path::new("/games/b")) && !one.add(Path::new("/games/a/")));
        one.choose("nes", Some("mesen"));
        one.save_beside(&file, &mut one_was).unwrap();

        let (mut two, told) = Kept::open(&file);
        assert_eq!((told, &two), (Opened::Read, &one));
        let mut two_was = two.clone();
        // Each changes something before either knows of the other's.
        assert!(one.remove(Path::new("/games/a")) && one.add(Path::new("/games/c")));
        one.choose("nes", None);
        one.choose("gb", Some("mgba"));
        assert!(!one.save_beside(&file, &mut one_was).unwrap());
        two.add(Path::new("/games/d"));
        two.choose("gb", Some("ares"));
        assert!(two.save_beside(&file, &mut two_was).unwrap());
        assert_eq!(two.folders, paths(&["/games/b", "/games/c", "/games/d"]));
        assert_eq!(two.programs, BTreeMap::from([("gb".into(), "ares".into())]), "the later word");
        assert_eq!(Kept::open(&file).0, two);
        std::fs::remove_dir_all(here).unwrap();
    }

    /// What each app did once, and which program of a folder's starts its game, reach the other.
    #[test]
    fn what_two_apps_took_over_and_chose_for_a_file_is_both_kept() {
        let here = folder("taken");
        let file = here.join("own-games.json");
        let mut one = Kept::default();
        let mut one_was = one.clone();
        one.add(Path::new("/games/a"));
        one.save_beside(&file, &mut one_was).unwrap();
        let mut two = Kept::open(&file).0;
        let mut two_was = two.clone();
        assert!(one.take_over("games", &paths(&["/games/old"])));
        one.files.insert("/games/a/Tide".into(), "/games/a/Tide/TIDE.EXE".into());
        assert!(two.take_over("market", &paths(&["/games/older"])));
        two.files.insert("/games/a/Moss".into(), "/games/a/Moss/MOSS.EXE".into());
        one.save_beside(&file, &mut one_was).unwrap();
        two.save_beside(&file, &mut two_was).unwrap();
        assert_eq!(two.files.len(), 2, "{:?}", two.files);
        // A folder that was removed since does not come back with either's next start.
        let mut next = Kept::open(&file).0;
        next.remove(Path::new("/games/old"));
        next.remove(Path::new("/games/older"));
        assert!(!next.take_over("games", &paths(&["/games/old"])));
        assert!(!next.take_over("market", &paths(&["/games/older"])));
        assert_eq!(next.folders, paths(&["/games/a"]));
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn what_another_app_saves_while_this_one_waits_for_its_turn_is_kept() {
        let here = folder("turn");
        let file = here.join("own-games.json");
        let mut kept = Kept::default();
        let mut was = kept.clone();
        kept.add(Path::new("/games/a"));
        kept.save_beside(&file, &mut was).unwrap();
        let mut other = kept.clone();
        other.add(Path::new("/games/b"));
        let turn = crate::turn::Turn::wait(&file);
        let (done, waiting) = std::sync::mpsc::channel();
        let there = file.clone();
        let saving = std::thread::spawn(move || {
            kept.add(Path::new("/games/c"));
            let taken = kept.save_beside(&there, &mut was).unwrap();
            done.send(()).unwrap();
            (kept, taken)
        });
        assert!(waiting.recv_timeout(std::time::Duration::from_millis(200)).is_err(), "it is not its turn yet");
        crate::library::write_private(&file, serde_json::to_string(&other).unwrap().as_bytes()).unwrap();
        drop(turn);
        let (kept, taken) = saving.join().unwrap();
        assert!(taken);
        assert_eq!(kept.folders, paths(&["/games/a", "/games/b", "/games/c"]));
        assert_eq!(Kept::open(&file).0, kept);
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn folders_come_back_after_another_app_set_a_damaged_list_aside() {
        let here = folder("aside");
        let file = here.join("own-games.json");
        let mut one = Kept::default();
        let mut one_was = one.clone();
        one.add(Path::new("/games/a"));
        one.add(Path::new("/games/b"));
        one.save_beside(&file, &mut one_was).unwrap();
        std::fs::write(&file, b"{\"folders\": [").unwrap();
        // The second app finds it damaged, and begins anew.
        let (mut two, told) = Kept::open(&file);
        assert!(matches!(told, Opened::SetAside(_)));
        let mut two_was = two.clone();
        two.add(Path::new("/games/c"));
        two.save_beside(&file, &mut two_was).unwrap();
        // The first still knows what was in it.
        one.choose("gb", Some("mgba"));
        assert!(one.save_beside(&file, &mut one_was).unwrap());
        assert_eq!(one.folders, paths(&["/games/c", "/games/a", "/games/b"]));
        // From then on it is one list again: what is removed is gone.
        two.remove(Path::new("/games/c"));
        two.save_beside(&file, &mut two_was).unwrap();
        one.add(Path::new("/games/d"));
        one.save_beside(&file, &mut one_was).unwrap();
        assert_eq!(Kept::open(&file).0.folders, paths(&["/games/a", "/games/b", "/games/d"]));
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn a_folder_removed_after_the_list_was_begun_anew_stays_gone() {
        let here = folder("anew");
        let file = here.join("own-games.json");
        let mut one = Kept::default();
        let mut one_was = one.clone();
        one.add(Path::new("/games/a"));
        one.add(Path::new("/games/b"));
        for (of, program) in [("nes", "mesen"), ("gb", "mgba"), ("gba", "mgba")] {
            one.choose(of, Some(program));
        }
        one.save_beside(&file, &mut one_was).unwrap();
        let mut two = Kept::open(&file).0;
        let mut two_was = two.clone();
        std::fs::write(&file, b"{\"folders\": [").unwrap();
        // The second app, which knew them too, writes them anew, with a later choice.
        two.choose("nes", Some("ares"));
        two.choose("gb", None);
        two.save_beside(&file, &mut two_was).unwrap();
        // What the first takes away now is its own word.
        one.remove(Path::new("/games/b"));
        one.choose("gba", None);
        assert!(one.save_beside(&file, &mut one_was).unwrap());
        assert_eq!(one.folders, paths(&["/games/a"]));
        assert_eq!(one.programs.get("gba"), None);
        // And what it left as it was does not go over the later choice; what the new list
        // lacks altogether is put back, as nobody can tell why it is not there.
        assert_eq!(one.programs.get("nes").map(String::as_str), Some("ares"));
        assert_eq!(one.programs.get("gb").map(String::as_str), Some("mgba"));
        assert_eq!(Kept::open(&file).0, one);
        two.add(Path::new("/games/c"));
        two.save_beside(&file, &mut two_was).unwrap();
        assert_eq!(two.folders, paths(&["/games/a", "/games/c"]));
        std::fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn an_apps_own_list_is_taken_in_once() {
        let mut kept = Kept::default();
        kept.add(Path::new("/games/a"));
        assert!(kept.take_over("games", &paths(&["/games/a", "/games/old"])));
        assert_eq!(kept.folders, paths(&["/games/a", "/games/old"]));
        kept.remove(Path::new("/games/old"));
        let mut again: Kept = serde_json::from_str(&serde_json::to_string(&kept).unwrap()).unwrap();
        assert!(!again.take_over("games", &paths(&["/games/old"])), "removed, and not brought back");
        assert!(again.take_over("market", &paths(&["/games/new"])));
        assert_eq!(again.folders, paths(&["/games/a", "/games/new"]));
    }

    #[test]
    fn what_cannot_be_read_is_kept_and_what_is_newer_is_handed_on() {
        let here = folder("kept");
        let file = here.join("own-games.json");
        std::fs::write(&file, br#"{"folders": ["/games/a"], "shelves": {"best": 3}}"#).unwrap();
        let mut kept = Kept::open(&file).0;
        let mut was = kept.clone();
        kept.add(Path::new("/games/b"));
        kept.save_beside(&file, &mut was).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().contains("\"best\": 3"));
        // Damaged while the app was open: set aside, and what the app knows is written.
        std::fs::write(&file, b"{\"folders\": [").unwrap();
        kept.add(Path::new("/games/c"));
        kept.save_beside(&file, &mut was).unwrap();
        assert_eq!(Kept::open(&file).0.folders.len(), 3);
        assert_eq!(
            std::fs::read_dir(&here).unwrap().flatten().filter(|one| one.file_name() != "own-games.json.lock").count(),
            2
        );
        // There, and not to be read: a folder of that name.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        kept.add(Path::new("/games/d"));
        assert!(kept.save_beside(&file, &mut was).is_err());
        assert!(file.is_dir());
        // One that could be replaced, though not read (a link that leads to itself), is left.
        #[cfg(unix)]
        {
            std::fs::remove_dir(&file).unwrap();
            std::os::unix::fs::symlink(&file, &file).unwrap();
            assert!(kept.save_beside(&file, &mut was).is_err());
            assert!(std::fs::symlink_metadata(&file).unwrap().is_symlink());
        }
        std::fs::remove_dir_all(here).unwrap();
    }
}
