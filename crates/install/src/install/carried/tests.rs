#[cfg(target_os = "linux")]
use super::super::gog::in_use;
use super::super::gog::{put_in_place, Kept};
use super::*;
use std::cell::{Cell, RefCell};
use std::time::Duration;

type Happening = Box<dyn FnOnce()>;

thread_local! {
    /// What happens after so many steps from now.
    static THEN: RefCell<Option<(u32, Happening)>> = const { RefCell::new(None) };
    static ON_TWO_DISKS: Cell<bool> = const { Cell::new(false) };
    /// The folders that were waited for until they were on the disk, each with what was in it.
    static SYNCED: RefCell<Vec<(PathBuf, Vec<String>)>> = const { RefCell::new(Vec::new()) };
}

pub(in crate::install) fn synced(folder: &Path) {
    let names = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let names = names.map(|entry| entry.file_name().to_string_lossy().to_string()).collect();
    SYNCED.with_borrow_mut(|synced| synced.push((folder.to_path_buf(), names)));
}

/// Was this name in this folder when the folder was last written through?
fn is_synced(folder: &Path, name: &str) -> bool {
    SYNCED.with_borrow(|synced| {
        let last = synced.iter().rev().find(|(of, _)| of == folder);
        last.is_some_and(|(_, names)| names.iter().any(|one| one == name))
    })
}

/// For tests of what is put in place elsewhere: what happens after so many steps, or nothing.
pub(in crate::install) fn then(happening: Option<(u32, Happening)>) {
    THEN.set(happening);
}

pub(in crate::install) fn on_two_disks(are: bool) {
    ON_TWO_DISKS.set(are);
}

pub(in crate::install) fn step() {
    let now = THEN.with_borrow_mut(|then| match then.take() {
        Some((0, happening)) => Some(happening),
        left => {
            *then = left.map(|(left, happening)| (left - 1, happening));
            None
        }
    });
    if let Some(happening) = now {
        happening();
    }
}

pub(in crate::install) fn rename_on_one_disk(from: &Path, to: &Path) -> std::io::Result<()> {
    match ON_TWO_DISKS.get() {
        true => Err(std::io::ErrorKind::CrossesDevices.into()),
        false => std::fs::rename(from, to),
    }
}

/// A folder all of this test's, gone after it.
struct Place(PathBuf);

impl Place {
    fn new(tag: &str) -> Place {
        Place::on(&std::env::temp_dir(), tag)
    }

    fn on(disk: &Path, tag: &str) -> Place {
        let root = disk.join(format!("crumpet-carried-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Place(root)
    }

    fn game(&self) -> PathBuf {
        self.0.join("7")
    }

    /// Install a version that brings these files, over what is there.
    fn install(&self, files: Files) -> Kept {
        let (fresh, brought) = self.unpacked(files);
        put_in_place(&fresh, &self.game(), brought, &starts).unwrap()
    }

    fn unpacked(&self, files: Files) -> (PathBuf, Brought) {
        let fresh = self.0.join("7.unpacking");
        let _ = std::fs::remove_dir_all(&fresh);
        let mut brought = Brought::default();
        for (name, text) in files {
            let file = fresh.join(name);
            write(&file, text);
            brought.add(&fresh, Path::new(name), sum_of(&file).unwrap()).unwrap();
        }
        (fresh, brought)
    }

    /// The person plays, at a time of their own: this many hours after the game was put there.
    fn play(&self, name: &str, text: &str, hours: u64) {
        let file = self.game().join(name);
        write(&file, text);
        at(&file, hours);
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.game().join(name)).unwrap_or_else(|e| format!("({e})"))
    }

    /// Every file under it, and what is in it, but for the lists.
    fn all(&self) -> Vec<String> {
        let mut found = Vec::new();
        let mut folders = vec![self.0.clone()];
        while let Some(here) = folders.pop() {
            for entry in std::fs::read_dir(here).unwrap().flatten() {
                let name = entry.path().strip_prefix(&self.0).unwrap().to_string_lossy().replace('\\', "/");
                match entry.file_type().unwrap() {
                    kind if kind.is_dir() => folders.push(entry.path()),
                    _ if name.ends_with(LIST) => {}
                    _ => found.push(format!("{name}={}", std::fs::read_to_string(entry.path()).unwrap_or_default())),
                }
            }
        }
        found.sort();
        found
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The program that starts a version, wherever in it that is.
fn starts(folder: &Path) -> Option<PathBuf> {
    let places = ["run", "bin/run", "G-1/run", "G-2/run", "G-3/bin/run"];
    places.into_iter().map(PathBuf::from).find(|run| folder.join(run).is_file())
}

type Files<'a> = &'a [(&'a str, &'a str)];

fn write(file: &Path, text: &str) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn at(file: &Path, hours: u64) {
    let at = SystemTime::now() + Duration::from_secs(hours * 3600);
    std::fs::File::options().write(true).open(file).unwrap().set_modified(at).unwrap();
}

#[test]
fn a_save_the_game_came_with_stays_the_one_that_was_played() {
    let place = Place::new("came-with");
    let version: Files = &[("run", "one"), ("data/save.dat", "new game"), ("level.pak", "level one")];
    place.install(version);
    place.play("data/save.dat", "forty hours", 40);
    let new: Files = &[("run", "two"), ("data/save.dat", "new game"), ("level.pak", "level two")];
    let kept = place.install(new);
    let wanted = [
        "7/data/save.dat (came with the game)=new game",
        "7/data/save.dat=forty hours",
        "7/level.pak=level two",
        "7/run=two",
    ];
    assert_eq!(place.all(), wanted);
    let save = place.game().join("data").join("save.dat");
    let said = format!("Done. Your own version of a file is used, and the game's is beside it: {}.", save.display());
    assert_eq!(kept.said("Done."), said);
    // Again and again, and each time there is one of the game's beside it and not one more.
    place.install(new);
    place.install(new);
    assert_eq!(place.all(), wanted);
    // One that no longer brings it has none to put there.
    place.install(&[("run", "two"), ("level.pak", "level two"), ("data/b", "b")]);
    assert_eq!(place.all(), ["7/data/b=b", "7/data/save.dat=forty hours", "7/level.pak=level two", "7/run=two"]);
    // And where the new version's is just what the person made of it, there is only that.
    let kept = place.install(&[("run", "two"), ("data/save.dat", "forty hours")]);
    assert_eq!(kept.said("Done."), "Done.");
    assert_eq!(place.all(), ["7/data/b=b", "7/data/save.dat=forty hours", "7/level.pak=level two", "7/run=two"]);
}

/// The game wrote it when it was first started; the next version has one of its own.
#[test]
fn a_file_only_the_newer_version_brings_does_not_take_the_place_of_the_persons() {
    let place = Place::new("newly");
    place.install(&[("run", "one")]);
    place.play("config.ini", "their settings", 1);
    place.install(&[("run", "two"), ("config.ini", "none")]);
    assert_eq!(place.read("config.ini"), "their settings");
    assert_eq!(place.read("config.ini (came with the game)"), "none");
}

/// Copied to another place and back, every file has another time and is still the game's.
#[test]
fn a_games_own_files_are_known_after_the_folder_was_copied() {
    let place = Place::new("copied");
    place.install(&[("run", "one"), ("level.pak", "level 1"), ("save.dat", "new game")]);
    for name in ["run", "level.pak", "save.dat"] {
        at(&place.game().join(name), 5);
    }
    // (As long as what it came with was: told apart by what is in it.)
    place.play("save.dat", "my game!", 5);
    let kept = place.install(&[("run", "two"), ("level.pak", "level 2"), ("save.dat", "new game")]);
    assert_eq!(kept.beside, Vec::<PathBuf>::new());
    let wanted =
        ["7/level.pak=level 2", "7/run=two", "7/save.dat (came with the game)=new game", "7/save.dat=my game!"];
    assert_eq!(place.all(), wanted);
}

/// A file of an older version goes along (it may be extra content), and is still the game's when
/// a later version brings it again.
#[test]
fn what_an_older_version_brought_is_never_taken_for_the_persons() {
    let place = Place::new("older-still");
    place.install(&[("run", "one"), ("map.pak", "map one")]);
    place.install(&[("run", "two")]);
    assert_eq!(place.read("map.pak"), "map one");
    let kept = place.install(&[("run", "three"), ("map.pak", "map three")]);
    assert_eq!(place.all(), ["7/map.pak=map three", "7/run=three"]);
    assert!(kept.beside.is_empty());
}

/// An update was cut short after the new version was in its place, and the person played before
/// it was done again: both have a save.
#[test]
fn of_two_saves_the_newest_is_read_and_the_other_is_beside_it() {
    for (tag, old, new, read, other) in [
        ("newer", 40, 50, "one minute", "forty hours"),
        // (They brought back an older one of theirs meanwhile.)
        ("older", 40, 30, "forty hours", "one minute"),
    ] {
        let place = Place::new(tag);
        place.install(&[("run", "one")]);
        place.play("save.dat", "forty hours", old);
        std::fs::rename(place.game(), place.0.join("7.replaced")).unwrap();
        let (fresh, brought) = place.unpacked(&[("run", "two")]);
        brought.write_with(&place.0.join("7.replaced"), &fresh).unwrap();
        std::fs::rename(fresh, place.game()).unwrap();
        place.play("save.dat", "one minute", new);
        let kept = place.install(&[("run", "three")]);
        assert_eq!(place.read("save.dat"), read);
        assert_eq!(place.read("save.dat (older)"), other);
        assert_eq!(place.all().len(), 3, "{:?}", place.all());
        let said = kept.said("Done.");
        let other = place.game().join("save.dat (older)");
        let wanted = "To go on from it, give it the name save.dat.";
        assert_eq!(said, format!("Done. An earlier version of save.dat was kept: {}. {wanted}", other.display()));
    }
}

/// A game that changed itself: parts of two versions do not go together.
#[test]
fn a_changed_program_or_something_very_large_is_kept_beside_the_new_one() {
    let place = Place::new("program");
    place.install(&[("run", "one"), ("tool", "#!/bin/sh\none"), ("level.pak", "one")]);
    place.play("tool", "#!/bin/sh\nchanged", 2);
    place.play("level.pak", "changed", 2);
    let level = std::fs::File::options().write(true).open(place.game().join("level.pak")).unwrap();
    level.set_len(LARGEST_SAVE + 1).unwrap();
    drop(level);
    let kept = place.install(&[("run", "two"), ("tool", "#!/bin/sh\ntwo"), ("level.pak", "two")]);
    assert_eq!(place.read("tool"), "#!/bin/sh\ntwo");
    assert_eq!(place.read("tool (older)"), "#!/bin/sh\nchanged");
    assert_eq!(place.read("level.pak"), "two");
    assert!(place.read("level.pak (older)").starts_with("changed"));
    // (To put the old program in place of the new one is no way to go on.)
    let said = kept.said("Done.");
    assert!(said.contains("To go on from it, give it the name level.pak."), "{said}");
    assert!(said.contains("The game uses its own tool.") && !said.contains("the name tool"), "{said}");
}

#[test]
fn a_folder_in_the_place_of_a_file_does_not_take_what_was_saved() {
    let place = Place::new("kinds");
    place.install(&[("run", "one"), ("a/level", "one"), ("b", "one"), ("c/level", "one"), ("d", "one")]);
    place.play("a/save", "theirs", 1);
    place.play("b", "theirs", 1);
    place.install(&[("run", "two"), ("a", "two"), ("b/level", "two"), ("c", "two"), ("d/level", "two")]);
    let wanted = [
        "7/a (older)/level=one",
        "7/a (older)/save=theirs",
        "7/a=two",
        "7/b (older)=theirs",
        "7/b/level=two",
        "7/c=two",
        "7/d/level=two",
        "7/run=two",
    ];
    assert_eq!(place.all(), wanted);
}

/// A game unpacked by Crumpet Fetch 0.14 or before, whose installer is gone: nothing says whose
/// a file is, and each is kept.
#[test]
fn what_was_changed_after_unpacking_is_kept_where_nothing_was_written_down() {
    let place = Place::new("no-list");
    place.install(&[("run", "#!one"), ("a.pak", "one"), ("save.dat", "new game"), ("b.pak", "one")]);
    std::fs::remove_file(place.game().join(LIST)).unwrap();
    place.play("save.dat", "forty hours", 40);
    place.play("own.dat", "theirs", 41);
    // (As an earlier update brought it along: it is older than the version it is in.)
    let long_ago = SystemTime::now() - Duration::from_secs(9_000_000);
    write(&place.game().join("config.ini"), "their settings");
    let config = std::fs::File::options().write(true).open(place.game().join("config.ini")).unwrap();
    config.set_modified(long_ago).unwrap();
    drop(config);
    let new: Files =
        &[("run", "#!two"), ("a.pak", "two"), ("b.pak", "two"), ("save.dat", "none"), ("config.ini", "none")];
    let kept = place.install(new);
    let wanted = [
        "7/a.pak (older)=one",
        "7/a.pak=two",
        "7/b.pak (older)=one",
        "7/b.pak=two",
        "7/config.ini (older)=their settings",
        "7/config.ini=none",
        "7/own.dat=theirs",
        "7/run (older)=#!one",
        "7/run=#!two",
        "7/save.dat (older)=forty hours",
        "7/save.dat=none",
    ];
    assert_eq!(place.all(), wanted);
    assert_eq!(kept.beside.len(), 4);
    // The one that was played is what is named.
    let played = place.game().join("save.dat (older)");
    let said = kept.said("Done.");
    let wanted = format!("like {}. To go on from one, give it the name it had: save.dat.", played.display());
    assert!(said.contains("Earlier versions of 4 files") && said.contains(&wanted), "{said}");
}

/// Half a list would make the other half of the game the person's.
#[test]
fn a_list_that_is_not_whole_is_none() {
    let place = Place::new("half");
    place.install(&[("run", "one"), ("a.pak", "one")]);
    let list = place.game().join(LIST);
    let whole = std::fs::read_to_string(&list).unwrap();
    assert!(Brought::of(&place.game()).1);
    for broken in [&whole[..whole.trim_end().rfind('\n').unwrap() + 1], "", "files 1\n", "files 1\nx y z a\n"] {
        std::fs::write(&list, broken).unwrap();
        assert!(!Brought::of(&place.game()).1, "{broken}");
    }
}

/// What cannot be moved: its folder cannot be read (here a link to a disk that is not there).
#[cfg(unix)]
#[test]
fn what_cannot_be_moved_is_said_and_is_no_reason_not_to_update_again() {
    let place = Place::new("left");
    let away = place.0.join("away");
    std::os::unix::fs::symlink(&away, place.game()).unwrap();
    let old = place.0.join("7.replaced");
    let kept = place.install(&[("run", "one")]);
    assert_eq!(kept.left, [old.as_path()]);
    let said = kept.said("Done.");
    let is_left = |folder: &Path| {
        let place = folder.display();
        format!(
            "Done. Not everything you saved could be moved: the rest is still in {place}. The next update tries again."
        )
    };
    assert_eq!(said, is_left(&old));
    // The second time it is put aside, where it is not in the way.
    let kept = place.install(&[("run", "two")]);
    let aside = place.0.join("7.kept-1");
    assert_eq!(kept.left, [aside.as_path()]);
    assert!(std::fs::read_link(&aside).is_ok() && !is_there(&old));
    assert_eq!(place.read("run"), "two");
    // And it is said each time, for as long as it is there.
    assert_eq!(place.install(&[("run", "three")]).said("Done."), is_left(&aside));
    // Also where the update fails: nothing else says where the saves are.
    let (fresh, brought) = place.unpacked(&[("run", "four")]);
    let gone = fresh.clone();
    THEN.set(Some((1, Box::new(move || std::fs::remove_dir_all(gone).unwrap()))));
    let failed = put_in_place(&fresh, &place.game(), brought, &starts).unwrap_err().to_string();
    assert!(THEN.take().is_none() && place.read("run") == "three");
    assert!(failed.ends_with(&format!("could not be moved is still in {}.", aside.display())), "{failed}");
    // Once the disk is back, what is there is brought in.
    write(&away.join("save.dat"), "forty hours");
    assert_eq!(place.install(&[("run", "five")]).said("Done."), "Done.");
    assert_eq!(place.read("save.dat"), "forty hours");
    assert!(!is_there(&aside));
}

/// One file cannot be moved, as one that another program holds open on Windows: a name that is
/// too long once more is put behind it.
#[test]
fn an_old_folder_that_still_holds_something_is_not_deleted() {
    let place = Place::new("one-left");
    let long = "s".repeat(250);
    place.install(&[("run", "one"), (&long, "#!came"), ("save.dat", "new game")]);
    place.play(&long, "#!theirs", 1);
    place.play("save.dat", "forty hours", 1);
    let kept = place.install(&[("run", "two"), (&long, "#!came too")]);
    let old = place.0.join("7.replaced");
    assert_eq!(kept.left, [old.as_path()]);
    assert_eq!(std::fs::read_to_string(old.join(&long)).unwrap(), "#!theirs");
    assert_eq!(place.read("save.dat"), "forty hours", "the rest is moved all the same");
    let kept = place.install(&[("run", "three"), (&long, "#!came too")]);
    assert_eq!(std::fs::read_to_string(kept.left[0].join(&long)).unwrap(), "#!theirs");
    assert_eq!(place.read("run"), "three");
}

#[test]
fn the_version_that_was_there_is_put_back_where_the_new_one_cannot_be_put_in_place() {
    let place = Place::new("back");
    place.install(&[("run", "one")]);
    place.play("save.dat", "forty hours", 1);
    let (fresh, brought) = place.unpacked(&[("run", "two")]);
    // Once the old one is taken away, the new one is gone.
    let gone = fresh.clone();
    THEN.set(Some((1, Box::new(move || std::fs::remove_dir_all(gone).unwrap()))));
    assert!(put_in_place(&fresh, &place.game(), brought, &starts).is_err());
    assert!(THEN.take().is_none(), "it was not asked to put the new one there");
    assert_eq!(place.all(), ["7/run=one", "7/save.dat=forty hours"]);
    // Also where it had been taken away by an update that was cut short.
    std::fs::rename(place.game(), place.0.join("7.replaced")).unwrap();
    let (fresh, brought) = place.unpacked(&[("run", "two")]);
    let gone = fresh.clone();
    THEN.set(Some((1, Box::new(move || std::fs::remove_dir_all(gone).unwrap()))));
    assert!(put_in_place(&fresh, &place.game(), brought, &starts).is_err());
    assert!(THEN.take().is_none());
    assert_eq!(place.all(), ["7/run=one", "7/save.dat=forty hours"]);
}

/// Another program (one that syncs the saves) takes the person's away just then.
#[test]
fn the_games_own_file_is_in_its_place_again_where_the_persons_could_not_be_put_there() {
    for step in 0..10 {
        let place = Place::new("vanished");
        place.install(&[("run", "one"), ("save.dat", "new game")]);
        place.play("save.dat", "forty hours", 40);
        let theirs = place.0.join("7.replaced/save.dat");
        THEN.set(Some((step, Box::new(move || drop(std::fs::remove_file(theirs))))));
        place.install(&[("run", "two"), ("save.dat", "new game")]);
        THEN.set(None);
        assert!(["forty hours", "new game"].contains(&&*place.read("save.dat")), "{step}: {:?}", place.all());
    }
}

/// Install these over what is there, with the power going after so many steps. Says whether it
/// came to its end before.
fn cut_short(place: &Place, files: Files, after: u32) -> bool {
    struct ThePower;
    let (fresh, brought) = place.unpacked(files);
    THEN.set(Some((after, Box::new(|| std::panic::resume_unwind(Box::new(ThePower))))));
    let game = place.game();
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| put_in_place(&fresh, &game, brought, &starts)));
    THEN.set(None);
    match done {
        Ok(done) => done.map(|_| true).unwrap(),
        Err(what) if what.is::<ThePower>() => false,
        Err(what) => std::panic::resume_unwind(what),
    }
}

/// For hundreds of installs, each written through to the disk: in memory, where there is that.
fn quick_disk() -> PathBuf {
    let memory = Path::new("/dev/shm");
    if memory.is_dir() {
        memory.to_path_buf()
    } else {
        std::env::temp_dir()
    }
}

/// Elsewhere than on Linux each file is waited for on its own, on a real disk.
const EVERY: u32 = if cfg!(target_os = "linux") { 4 } else { 16 };

/// Every moment an update can be cut short at, once or twice, with the game played in between
/// or not, and with the folders on one disk or on two.
#[test]
fn an_update_cut_short_anywhere_and_done_again_loses_nothing() {
    let first: Files = &[
        ("start.sh", "one"),
        ("run", "one"),
        ("save.dat", "new game"),
        ("tool", "#!one"),
        ("old/a", "one"),
        ("lib/a", "one"),
    ];
    let second: Files = &[
        ("start.sh", "two"),
        ("run", "two"),
        ("save.dat", "new game"),
        ("tool", "#!two"),
        ("lib/a", "two"),
        ("ini", "two"),
    ];
    let third: Files = &[
        ("start.sh", "three"),
        ("run", "three"),
        ("save.dat", "newer"),
        ("tool", "#!three"),
        ("lib/a", "three"),
        ("ini", "three"),
    ];
    let disk = quick_disk();
    let mut tried = 0;
    for (on_two_disks, played) in [(false, false), (false, true), (true, false), (true, true)] {
        let (mut from, mut then) = (0, 0);
        while from < 60 {
            let (one, two) = (from, then);
            ON_TWO_DISKS.set(on_two_disks);
            let place = Place::on(&disk, "cut");
            place.install(first);
            let mut theirs = vec!["forty hours", "#!changed", "own one", "own two", "settings"];
            place.play("save.dat", "forty hours", 40);
            place.play("tool", "#!changed", 40);
            place.play("saves/one", "own one", 40);
            place.play("lib/two", "own two", 40);
            place.play("ini", "settings", 40);
            let what = format!("two disks {on_two_disks}, played {played}, cut at {one} and {two}");
            let times = |text: &str| place.all().iter().filter(|file| file.ends_with(&format!("={text}"))).count();
            let is_kept = |text: &&str| times(text) > 0;
            let mut newest = "forty hours";
            let mut play = |hours, text| {
                assert!(theirs.iter().all(is_kept), "{what}: {:#?}", place.all());
                if played && place.game().join("run").is_file() {
                    place.play("save.dat", text, hours);
                    place.play("saves/three", text, hours);
                    // (What they saved over where it lay is gone by their own hand.)
                    theirs.retain(is_kept);
                    theirs.push(text);
                    newest = text;
                }
            };
            let first_whole = cut_short(&place, second, one);
            play(50, "one minute");
            let second_whole = cut_short(&place, second, two);
            play(60, "two minutes");
            let kept = place.install(third);
            ON_TWO_DISKS.set(false);
            tried += 1;
            let all = place.all();
            let what = format!("{what}: {all:#?}");
            // (Those of a minute were played into two files.)
            let is_right = |text: &&str| if text.contains("minute") { is_kept(text) } else { times(text) == 1 };
            assert!(theirs.iter().all(is_right), "each of {theirs:?}, and once: {what}");
            assert!(kept.left.is_empty() && all.iter().all(|file| file.starts_with("7/")), "{what}");
            assert_eq!(std::fs::read_dir(&place.0).unwrap().count(), 1, "{what}");
            assert!(!all.iter().any(|file| file.contains(COMING) || file.contains(START_HELD)), "{what}");
            let starts = all.iter().filter(|file| file.contains("start.sh")).collect::<Vec<_>>();
            assert_eq!(starts, ["7/start.sh=three"], "{what}");
            assert_eq!(
                [place.read("run"), place.read("lib/a"), place.read("tool")],
                ["three", "three", "#!three"],
                "{what}"
            );
            // The newest is the one that is read.
            assert_eq!(place.read("save.dat"), newest, "{what}");
            assert_eq!(place.read("ini"), "settings", "{what}");
            // (The second cut not at every step, but at other ones after each first.)
            then += EVERY;
            if second_whole {
                (from, then) = (from + 1, (from + 1) % EVERY);
            }
            if second_whole && first_whole {
                break;
            }
        }
    }
    assert!(tried > 600 / EVERY, "{tried}");
}

/// The person moved the game to another disk and left a link to it.
#[cfg(target_os = "linux")]
#[test]
fn a_game_on_another_disk_is_updated_with_what_was_saved_there() {
    use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
    let place = Place::new("disk");
    let other = Place(PathBuf::from(format!("/dev/shm/crumpet-carried-{}", std::process::id())));
    if std::fs::create_dir_all(&other.0).is_err() {
        return;
    }
    let disk = |path: &Path| std::fs::metadata(path).unwrap().dev();
    if disk(&place.0) == disk(&other.0) {
        ON_TWO_DISKS.set(true);
    }
    place.install(&[("run", "one"), ("save.dat", "new game")]);
    for name in ["run", "save.dat", LIST] {
        std::fs::copy(place.game().join(name), other.0.join(name)).unwrap();
    }
    std::fs::remove_dir_all(place.game()).unwrap();
    symlink(&other.0, place.game()).unwrap();
    place.play("save.dat", "forty hours", 40);
    place.play("saves/one", "theirs", 41);
    std::fs::set_permissions(other.0.join("saves/one"), std::fs::Permissions::from_mode(0o600)).unwrap();
    symlink("one", other.0.join("saves/last")).unwrap();
    let was = written(&other.0.join("saves/one"));
    let kept = place.install(&[("run", "two"), ("save.dat", "new game")]);
    ON_TWO_DISKS.set(false);
    assert!(kept.left.is_empty() && kept.beside.is_empty());
    assert_eq!([place.read("run"), place.read("save.dat"), place.read("saves/one")], ["two", "forty hours", "theirs"]);
    assert_eq!(written(&place.game().join("saves/one")), was, "which of two is the newest is told by it");
    assert_eq!(std::fs::metadata(place.game().join("saves/one")).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::read_link(place.game().join("saves/last")).unwrap(), Path::new("one"));
    assert!(!is_there(&place.0.join("7.replaced")) && !is_there(&other.0.join("save.dat")));
}

/// A link of the person's own (their saves are in a folder that is synced) is theirs, and one of
/// the game's is the new version's.
#[cfg(unix)]
#[test]
fn a_link_the_person_made_is_still_what_the_game_reads() {
    use std::os::unix::fs::symlink;
    let place = Place::new("links");
    let synced = place.0.join("synced");
    write(&synced, "forty hours");
    let version = |text| {
        let (fresh, brought) = place.unpacked(&[("run", text), ("save.dat", "new game"), ("lib.1", text)]);
        symlink("lib.1", fresh.join("lib")).unwrap();
        put_in_place(&fresh, &place.game(), brought, &starts).unwrap()
    };
    version("one");
    std::fs::remove_file(place.game().join("save.dat")).unwrap();
    symlink(&synced, place.game().join("save.dat")).unwrap();
    std::fs::remove_file(place.game().join("lib")).unwrap();
    symlink("run", place.game().join("lib")).unwrap();
    symlink("save.dat", place.game().join("own")).unwrap();
    version("two");
    assert_eq!(std::fs::read_link(place.game().join("save.dat")).unwrap(), synced);
    assert_eq!(place.read("save.dat (came with the game)"), "new game");
    assert_eq!(std::fs::read_link(place.game().join("lib")).unwrap(), Path::new("lib.1"));
    // One the person made that leads to something in the game is no less theirs.
    assert_eq!(std::fs::read_link(place.game().join("lib (older)")).unwrap(), Path::new("run"));
    assert_eq!(std::fs::read_link(place.game().join("own")).unwrap(), Path::new("save.dat"));
    version("three");
    assert!(!is_there(&place.game().join("lib (older 2)")), "and the game's own are known");
}

/// What Crumpet Fetch 0.14 did with a new version: its putting in place and `carry_over`, copied.
fn install_as_0_14(place: &Place, files: Files) {
    fn carry_over(old: &Path, new: &Path) {
        for entry in std::fs::read_dir(old).unwrap().flatten() {
            let (from, to) = (entry.path(), new.join(entry.file_name()));
            match is_there(&to) {
                false => std::fs::rename(&from, &to).unwrap(),
                true if is_folder(&to) && is_folder(&from) => carry_over(&from, &to),
                true => {}
            }
        }
    }
    let (fresh, _) = place.unpacked(files);
    let old = place.0.join("7.replaced");
    let was_there = is_there(&place.game());
    if was_there {
        std::fs::rename(place.game(), &old).unwrap();
    }
    std::fs::rename(fresh, place.game()).unwrap();
    if was_there {
        carry_over(&old, &place.game());
        std::fs::remove_dir_all(old).unwrap();
    }
}

/// Another Crumpet app may be older: it takes the list along into a version it knows nothing of.
#[test]
fn a_version_an_older_crumpet_put_there_is_not_taken_for_what_the_person_changed() {
    let place = Place::new("mixed");
    let version: Files = &[("run", "#!one"), (GAME_INFO, "G 1"), ("level.pak", "level one"), ("save.dat", "new game")];
    place.install(version);
    place.play("save.dat", "forty hours", 40);
    std::thread::sleep(Duration::from_millis(20));
    install_as_0_14(&place, &[("run", "#!two"), (GAME_INFO, "G 2"), ("level.pak", "level two!")]);
    let kept = place.install(&[("run", "#!three"), (GAME_INFO, "G 3"), ("level.pak", "level three")]);
    assert_eq!([place.read("run"), place.read("level.pak")], ["#!three", "level three"]);
    assert_eq!([place.read("level.pak (older)"), place.read("save.dat")], ["level two!", "forty hours"]);
    assert_eq!(kept.beside, [place.game().join("level.pak (older)")]);
    // From then on it is known again.
    place.play("level.pak", "their own level", 50);
    place.install(&[("run", "#!four"), (GAME_INFO, "G 4"), ("level.pak", "level four")]);
    assert_eq!(place.read("level.pak"), "their own level");
}

/// A power cut soon after an install that did not wait for the disk leaves empty files.
#[test]
fn installing_again_mends_files_that_were_emptied() {
    let place = Place::new("emptied");
    let version: Files =
        &[("start.sh", "#!one"), (GAME_INFO, "G 1"), ("level.pak", "level one"), ("lib.so", "\x7fELF one")];
    place.install(version);
    for (name, _) in version {
        std::fs::File::create(place.game().join(name)).unwrap();
    }
    let kept = place.install(version);
    for (name, text) in version {
        assert_eq!(place.read(name), *text);
    }
    assert!(!kept.said("Done.").contains("Your own"), "{}", kept.said("Done."));
    // Nor is an empty one read where the person has two.
    place.play("own.dat", "forty hours", 1);
    std::fs::rename(place.game(), place.0.join("7.replaced")).unwrap();
    place.install(version);
    std::fs::rename(place.game(), place.0.join("7.kept-1")).unwrap();
    place.install(version);
    place.play("own.dat", "", 9);
    place.install(version);
    assert_eq!(place.read("own.dat"), "");
    std::fs::rename(place.game(), place.0.join("7.kept-1")).unwrap();
    place.install(version);
    place.play("own.dat", "one minute", 2);
    place.install(version);
    assert_eq!(place.read("own.dat"), "one minute");
}

/// What starts the game and what it says of itself are never the person's or an older version's,
/// whatever was done to them.
#[test]
fn what_starts_the_game_is_always_the_new_versions() {
    let place = Place::new("starts");
    let version = |text: &'static str| [("start.sh", text), (GAME_INFO, text), ("data/start.sh", text)];
    place.install(&version("one"));
    for name in ["start.sh", "data/start.sh"] {
        place.play(name, "changed", 5);
    }
    let kept = place.install(&version("two"));
    assert_eq!(place.read("start.sh"), "two");
    assert_eq!(place.read("start.sh (older)"), "changed");
    assert_eq!(kept.parts, [place.game().join("start.sh (older)")]);
    assert_eq!(place.read("data/start.sh"), "changed", "in a folder it is a file like any other");
    // Also where both are the person's.
    place.play("start.sh", "changed again", 90);
    std::fs::rename(place.game(), place.0.join("7.kept-1")).unwrap();
    place.install(&version("three"));
    assert_eq!(place.read("start.sh"), "three");
    place.play(GAME_INFO, "changed", 95);
    place.install(&version("four"));
    assert_eq!([place.read("start.sh"), place.read(GAME_INFO)], ["four", "four"]);
}

#[test]
fn a_program_is_told_by_how_it_begins() {
    let place = Place::new("programs");
    for (text, program) in [("\x7fELF..", true), ("MZ..", true), ("#!/bin/sh", true), ("\x7fEL", false), ("", false)] {
        place.play("it", text, 1);
        assert_eq!(is_program(&place.game().join("it")), program, "{text}");
        // The person's is not used in its place, and the new version's program not replaced.
        let place = Place::new("programs-kept");
        place.install(&[("it", "a")]);
        place.play("it", text, 1);
        place.install(&[("it", "b")]);
        assert_eq!(place.read("it") == "b", program || text.is_empty(), "{text}");
        place.install(&[("it", "a")]);
        place.play("it", "changed", 1);
        place.install(&[("it", text)]);
        assert_eq!(place.read("it") == text, program, "{text}");
    }
}

/// The saves are in a folder that is synced, or on another disk.
#[cfg(unix)]
#[test]
fn a_folder_of_saves_that_is_a_link_stays_in_use() {
    use std::os::unix::fs::symlink;
    let place = Place::new("link-folder");
    let synced = place.0.join("synced");
    let version: Files = &[("run", "one"), ("saves/README", "saves go here"), ("game/tool", "#!a"), ("game/a", "a")];
    place.install(version);
    for name in ["saves", "game"] {
        std::fs::create_dir_all(&synced).unwrap();
        std::fs::rename(place.game().join(name), synced.join(name)).unwrap();
        symlink(synced.join(name), place.game().join(name)).unwrap();
    }
    write(&place.game().join("saves/one.sav"), "forty hours");
    for _ in 0..2 {
        let kept = place.install(version);
        assert_eq!(place.read("saves/one.sav"), "forty hours");
        assert!(is_link(&place.game().join("saves")));
        assert_eq!(place.read("saves (came with the game)/README"), "saves go here");
        assert!(!is_there(&place.game().join("saves (came with the game 2)")));
        assert!(kept.used.contains(&place.game().join("saves")), "{kept:?}");
        // But a part of the game that was moved away to make room is of the old version.
        assert!(!is_link(&place.game().join("game")) && place.read("game/tool") == "#!a");
        assert!(is_link(&place.game().join("game (older)")));
    }
    // One with something of the person's in it is not put aside for the link.
    std::fs::rename(place.game(), place.0.join("7.kept-1")).unwrap();
    let (fresh, brought) = place.unpacked(version);
    brought.write_with(Path::new(""), &fresh).unwrap();
    std::fs::rename(fresh, place.game()).unwrap();
    place.play("saves/two.sav", "one minute", 1);
    place.install(version);
    assert_eq!(place.read("saves/two.sav"), "one minute");
    assert_eq!(place.read("saves (older)/one.sav"), "forty hours");
}

#[test]
fn a_folder_that_was_copied_without_its_times_loses_nothing() {
    for (tag, saves) in [("times", 0), ("many", 5)] {
        let place = Place::new(tag);
        place.install(&[("run", "#!one"), ("a.pak", "one"), ("save.dat", "new game")]);
        std::fs::remove_file(place.game().join(LIST)).unwrap();
        place.play("save.dat", "forty hours", 40);
        // Everything of one moment, or more saves put back at one than the game has files.
        for name in ["run", "a.pak", "save.dat"].iter().filter(|_| saves == 0) {
            at(&place.game().join(name), 100);
        }
        for number in 0..saves {
            place.play(&format!("saves/{number}"), "theirs", 40);
        }
        let kept = place.install(&[("run", "#!two"), ("a.pak", "two"), ("save.dat", "new game")]);
        assert_eq!(place.read("save.dat (older)"), "forty hours", "{tag}");
        assert!(kept.beside.contains(&place.game().join("save.dat (older)")));
    }
}

/// The new version brings the empty file that the game saves into: nothing speaks for it.
#[test]
fn an_empty_file_is_never_read_in_place_of_what_may_be_a_save() {
    let place = Place::new("empty-new");
    place.install(&[("run", "#!one"), ("save.dat", ""), ("a.pak", "one")]);
    std::fs::remove_file(place.game().join(LIST)).unwrap();
    place.play("save.dat", "forty hours", 40);
    let kept = place.install(&[("run", "#!two"), ("save.dat", ""), ("a.pak", "two")]);
    assert_eq!(place.read("save.dat"), "forty hours");
    assert_eq!(kept.used, [place.game().join("save.dat")]);
}

/// Version one by an older Crumpet, two without a file that it had, and three with it again.
#[test]
fn a_file_left_from_before_the_list_does_not_take_the_place_of_a_newer_one() {
    let place = Place::new("left-over");
    install_as_0_14(&place, &[("run", "one"), ("map.pak", "map one"), ("b", "one")]);
    place.play("own.dat", "forty hours", 40);
    place.install(&[("run", "two"), ("b", "two")]);
    assert_eq!([place.read("map.pak"), place.read("own.dat")], ["map one", "forty hours"]);
    // The person goes on with theirs: from then on it is known to be.
    place.play("own.dat", "sixty hours", 60);
    let kept = place.install(&[("run", "three"), ("map.pak", "map three"), ("own.dat", ""), ("b", "three")]);
    assert_eq!([place.read("map.pak"), place.read("map.pak (older)")], ["map three", "map one"]);
    assert_eq!(kept.beside, [place.game().join("map.pak (older)")]);
    assert_eq!(place.read("own.dat"), "sixty hours");
}

/// An installer that is kept says what the version brought that an older Crumpet unpacked.
#[test]
fn what_an_installer_says_is_as_good_as_a_list() {
    let place = Place::new("said");
    let one: Files = &[("run", "#!one"), (GAME_INFO, "G 1"), ("save.dat", "new game"), ("a.pak", "one")];
    let said = |files: Files| {
        let mut brought = Brought::default();
        for (name, text) in files {
            let mut sum = flate2::Crc::new();
            sum.update(text.as_bytes());
            brought.add_said(Path::new(name), text.len() as u64, sum.sum());
        }
        brought
    };
    install_as_0_14(&place, one);
    place.play("save.dat", "forty hours", 40);
    place.play("map.pak", "of a version before, or theirs", 0);
    let other: Files = &[("run", "#!one"), (GAME_INFO, "G 0"), ("save.dat", "new game"), ("a.pak", "one")];
    assert!(!write_down(&place.game(), &[said(other)]).unwrap(), "that of another version says nothing");
    assert!(!is_written_down(&place.game()));
    assert!(write_down(&place.game(), &[said(other), said(one)]).unwrap() && is_written_down(&place.game()));
    let two: Files =
        &[("run", "#!two"), (GAME_INFO, "G 2"), ("save.dat", "new game"), ("a.pak", "two"), ("map.pak", "map two")];
    let kept = place.install(two);
    assert_eq!([place.read("save.dat"), place.read("a.pak")], ["forty hours", "two"]);
    assert_eq!(kept.used, [place.game().join("save.dat")]);
    // What it does not name may be the person's.
    assert_eq!(kept.beside, [place.game().join("map.pak (older)")]);
}

/// "Hard" chosen by copying one file of the game's over another.
#[test]
fn a_file_of_the_games_copied_over_another_is_the_persons_choice() {
    let place = Place::new("preset");
    let version: Files = &[("run", "one"), ("config.ini", "medium"), ("presets/hard/config.ini", "hard")];
    place.install(version);
    place.play("config.ini", "hard", 3);
    place.install(version);
    assert_eq!([place.read("config.ini"), place.read("presets/hard/config.ini")], ["hard", "hard"]);
    assert_eq!(place.read("config.ini (came with the game)"), "medium");
}

/// Nothing is deleted before what takes its place is on the disk, by its name.
#[test]
fn what_is_new_is_written_through_before_what_is_old_goes() {
    for (step, on_two_disks) in (0..40).flat_map(|step| [(step, false), (step, true)]) {
        ON_TWO_DISKS.set(on_two_disks);
        SYNCED.take();
        let place = Place::new("synced");
        place.install(&[("run", "one"), ("save.dat", "new game")]);
        place.play("save.dat", "forty hours", 40);
        place.play("saves/deep/one", "theirs", 40);
        let (fresh, brought) = place.unpacked(&[("run", "two"), ("save.dat", "new game")]);
        let (game, new) = (place.game(), fresh.clone());
        THEN.set(Some((
            step,
            Box::new(move || {
                let what = format!("step {step}, two disks {on_two_disks}");
                let is_new = std::fs::read_to_string(game.join("run")).is_ok_and(|text| text == "two");
                assert!(!is_new || is_synced(&new, "run"), "{what}: the new version");
                let old = game.with_extension("replaced");
                for (folder, name) in [("", "save.dat"), ("saves/deep", "one"), ("saves", "deep")] {
                    let is_copied = on_two_disks && is_new && !is_there(&old.join(folder).join(name));
                    let into = if folder.is_empty() { game.clone() } else { game.join(folder) };
                    assert!(!is_copied || is_synced(&into, name), "{what}: {name}");
                }
                if cfg!(target_os = "linux") && is_new && !is_there(&old) {
                    assert!(is_synced(&game, "save.dat") && is_synced(&game, "saves"), "{what}: before the last of it");
                }
            }),
        )));
        put_in_place(&fresh, &place.game(), brought, &starts).unwrap();
        THEN.set(None);
        ON_TWO_DISKS.set(false);
    }
}

#[test]
fn extra_content_is_written_through_before_what_it_takes_the_place_of_goes() {
    let place = Place::new("synced-extra");
    place.install(&[("start.sh", "one"), ("level.pak", "one")]);
    let extra = extra_with(&place, &[("level.pak", "a skin")]);
    super::super::gog::unpack_over(&extra, &place.game(), &mut |_, _| true).unwrap();
    assert_eq!(place.read("level.pak"), "a skin");
    assert!(is_synced(&place.0.join("7.adding"), "level.pak"));
}

/// An installer of extra content that holds these.
fn extra_with(place: &Place, files: Files) -> PathBuf {
    let extra = place.0.join("extra.sh");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&extra).unwrap());
    let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, text) in files {
        zip.start_file(format!("data/noarch/{name}"), plain).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    extra
}

#[test]
fn extra_content_does_not_take_what_the_person_changed() {
    let place = Place::new("extra-theirs");
    place.install(&[("start.sh", "one"), ("level.pak", "one"), ("data/config.ini", "plain"), ("data/save.dat", "")]);
    place.play("data/config.ini", "my keys", 40);
    place.play("data/save.dat", "forty hours", 40);
    let content: Files = &[("level.pak", "a skin"), ("data/config.ini", "with a skin"), ("data/save.dat", "a start")];
    let extra = extra_with(&place, content);
    // Added, and added once more: each of theirs is there once.
    for _ in 0..2 {
        super::super::gog::unpack_over(&extra, &place.game(), &mut |_, _| true).unwrap();
        std::fs::rename(&extra, place.0.join("kept.sh")).unwrap();
        let _ = std::fs::remove_file(place.0.join("7.lock"));
        let all: Vec<String> = place.all().into_iter().filter(|file| file.starts_with("7/")).collect();
        let wanted = [
            "7/data/config.ini (older)=my keys",
            "7/data/config.ini=with a skin",
            "7/data/save.dat (older)=forty hours",
            "7/data/save.dat=a start",
            "7/level.pak=a skin",
            "7/start.sh=one",
        ];
        assert_eq!(all, wanted);
        std::fs::rename(place.0.join("kept.sh"), &extra).unwrap();
    }
    // Played on, it is another one of theirs, and both stay.
    place.play("data/save.dat", "fifty hours", 50);
    super::super::gog::unpack_over(&extra, &place.game(), &mut |_, _| true).unwrap();
    assert_eq!(place.read("data/save.dat (older)"), "forty hours");
    assert_eq!(place.read("data/save.dat (older 2)"), "fifty hours");
}

/// A clock that was lost, or a copy that kept no times, gives a file the first day there is.
#[test]
fn a_save_without_a_time_is_read_and_not_taken_for_the_games() {
    let place = Place::new("no-time");
    let version: Files = &[("gameinfo", "1"), ("run", "one"), ("save.dat", "new game")];
    place.install(version);
    std::fs::remove_file(place.game().join(LIST)).unwrap();
    // As large as the one the game came with.
    place.play("save.dat", "40 hours", 40);
    let file = std::fs::File::options().write(true).open(place.game().join("save.dat")).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
    // (Windows moves no folder with an open file in it.)
    drop(file);
    let mut said = Brought::default();
    version.iter().for_each(|(name, text)| {
        let mut sum = flate2::Crc::new();
        sum.update(text.as_bytes());
        said.add_said(Path::new(name), text.len() as u64, sum.sum());
    });
    assert!(write_down(&place.game(), &[said]).unwrap());
    place.install(&[("gameinfo", "2"), ("run", "two"), ("save.dat", "newer one")]);
    assert_eq!(place.read("save.dat"), "40 hours", "{:#?}", place.all());
}

/// It is asked whether the game runs, and then it is written through to the disk for minutes.
#[cfg(target_os = "linux")]
#[test]
fn a_game_that_is_started_while_it_is_updated_keeps_its_folder() {
    let place = Place::new("started");
    let (mut refused, mut done) = (0, 0);
    let aside = place.0.join("7.kept-1").join("save.dat");
    // Also with a save of the version before that could not be moved until now.
    for (after, has_aside) in (0..40).flat_map(|after| [(after, false), (after, true)]) {
        let _ = std::fs::remove_dir_all(place.game());
        place.install(&[("start.sh", "one"), ("run", "one")]);
        let game = place.game();
        let _ = std::fs::remove_dir_all(aside.parent().unwrap());
        if has_aside {
            write(&aside, "ten hours");
        }
        let was_aside = std::rc::Rc::new(Cell::new(false));
        let (is_aside, there) = (was_aside.clone(), aside.clone());
        let started = std::rc::Rc::new(RefCell::new(None));
        let (begins, happened) = (started.clone(), std::rc::Rc::new(Cell::new(false)));
        let happens = happened.clone();
        let (fresh, brought) = place.unpacked(&[("start.sh", "two"), ("run", "two")]);
        THEN.set(Some((
            after,
            Box::new(move || {
                happens.set(true);
                // (Only the version that goes: whether the new one can be started is another test.)
                if std::fs::read_to_string(game.join("start.sh")).is_ok_and(|text| text == "one") {
                    is_aside.set(there.is_file());
                    let mut plays = std::process::Command::new("sh");
                    plays.args(["-c", "read wait; echo forty hours > save.dat"]).current_dir(&game);
                    *begins.borrow_mut() = Some(plays.stdin(std::process::Stdio::piped()).spawn().unwrap());
                }
            }),
        )));
        let update = put_in_place(&fresh, &place.game(), brought, &starts);
        THEN.set(None);
        let playing = started.borrow_mut().take();
        if let Some(mut playing) = playing {
            drop(playing.stdin.take());
            assert!(playing.wait().unwrap().success(), "{after}: it saved into a folder that is gone");
            assert!(update.unwrap_err().to_string().contains("Close the game first"), "{after}");
            assert_eq!([place.read("run"), place.read("save.dat")], ["one", "forty hours\n"], "{after}");
            assert_eq!(was_aside.get(), aside.is_file(), "{after}: it came into a game that runs");
            refused += 1;
        } else {
            update.unwrap();
            assert_eq!([place.read("run"), place.read("start.sh")], ["two", "two"], "{after}");
            done += 1;
        }
        if !happened.get() && has_aside {
            break;
        }
    }
    assert!(refused > 0 && done > 1, "{refused} {done}");
}

/// Started before what was saved is there, the game would begin anew, and save that over it.
#[test]
fn the_new_version_is_not_started_before_what_was_saved_is_in_it() {
    for on_two_disks in [false, true] {
        let place = Place::new("held");
        for after in 0.. {
            let _ = std::fs::remove_dir_all(place.game());
            place.install(&[("start.sh", "one"), ("save.dat", "new game")]);
            place.play("save.dat", "forty hours", 40);
            place.play("saves/one", "own one", 40);
            let game = place.game();
            let happened = std::rc::Rc::new(Cell::new(false));
            let happens = happened.clone();
            let (fresh, brought) = place.unpacked(&[("start.sh", "two"), ("save.dat", "new game")]);
            ON_TWO_DISKS.set(on_two_disks);
            THEN.set(Some((
                after,
                Box::new(move || {
                    happens.set(true);
                    let read = |name: &str| std::fs::read_to_string(game.join(name)).unwrap_or_default();
                    let saves = [read("save.dat"), read("saves/one")];
                    if ["one", "two"].contains(&read("start.sh").as_str()) {
                        assert_eq!(saves, ["forty hours", "own one"], "at {after}, two disks {on_two_disks}");
                    }
                }),
            )));
            put_in_place(&fresh, &place.game(), brought, &starts).unwrap();
            THEN.set(None);
            ON_TWO_DISKS.set(false);
            assert_eq!([place.read("start.sh"), place.read("save.dat")], ["two", "forty hours"]);
            assert!(!place.all().iter().any(|file| file.contains(START_HELD) || file.contains("start.sh (")));
            if !happened.get() {
                assert!(after > 3, "{after}");
                break;
            }
        }
    }
}

/// A program that is started as it is, on Windows, where no script can stand in for it: nobody
/// can open it, and so not start it, before everything is there.
#[cfg(windows)]
#[test]
fn a_program_is_not_started_before_what_was_saved_is_beside_it() {
    let place = Place::new("shut");
    let update = |files: Files| {
        let (fresh, brought) = place.unpacked(files);
        super::super::gog::put_in_place_held(&fresh, &place.game(), brought, &starts)
    };
    let mut was_shut = 0;
    for after in 0.. {
        let _ = std::fs::remove_dir_all(place.game());
        update(&[("run", "one"), ("save.dat", "new game")]).unwrap();
        place.play("save.dat", "forty hours", 40);
        write(&place.0.join("7.kept-1").join("two.dat"), "ten hours");
        let (game, happened) = (place.game(), std::rc::Rc::new(Cell::new((false, false))));
        let happens = happened.clone();
        THEN.set(Some((
            after,
            Box::new(move || {
                let program = std::fs::read_to_string(game.join("run"));
                happens.set((true, program.is_err() && game.join("run").is_file()));
                if program.is_ok() {
                    assert_eq!(std::fs::read_to_string(game.join("save.dat")).unwrap(), "forty hours", "at {after}");
                }
            }),
        )));
        let kept = update(&[("run", "two"), ("save.dat", "new game")]).unwrap();
        THEN.set(None);
        assert_eq!(
            [place.read("run"), place.read("save.dat"), place.read("two.dat")],
            ["two", "forty hours", "ten hours"]
        );
        assert!(kept.left.is_empty() && kept.parts.is_empty());
        was_shut += u32::from(happened.get().1);
        if !happened.get().0 {
            break;
        }
    }
    assert!(was_shut > 1, "{was_shut}");
}

/// Such a program runs: nothing comes into its folder.
#[cfg(windows)]
#[test]
fn what_was_set_aside_does_not_come_into_a_game_that_runs() {
    let place = Place::new("shut-runs");
    let (fresh, _) = place.unpacked(&[("level.pak", "one")]);
    let put = |fresh: &Path| {
        let starts = |_: &Path| Some(PathBuf::from("Play.exe"));
        super::super::gog::put_in_place_held(fresh, &place.game(), Brought::default(), &starts)
    };
    std::fs::copy(std::env::current_exe().unwrap(), fresh.join("Play.exe")).unwrap();
    put(&fresh).unwrap();
    write(&place.0.join("7.kept-1").join("one.dat"), "an hour");
    let mut runs = std::process::Command::new(place.game().join("Play.exe"));
    runs.args(["--ignored", "--exact", "install::carried::tests::a_program_that_waits"]);
    let mut runs = runs.current_dir(std::env::temp_dir()).spawn().unwrap();
    let refused = put(&place.unpacked(&[("Play.exe", "three")]).0);
    runs.kill().unwrap();
    runs.wait().unwrap();
    assert!(refused.unwrap_err().to_string().contains("Close the game first"));
    assert!(place.0.join("7.kept-1").join("one.dat").is_file() && place.read("level.pak") == "one");
}

#[cfg(windows)]
#[test]
#[ignore = "what the test above starts"]
fn a_program_that_waits() {
    std::thread::sleep(Duration::from_secs(60));
}

/// The same of an update after one that was cut short, or that could not move everything.
#[test]
fn the_version_that_is_there_is_not_started_while_saves_come_back_into_it() {
    let place = Place::on(&quick_disk(), "held-again");
    let mut cuts = 0;
    let every = if cfg!(target_os = "linux") { 1 } else { 5 };
    for (cut, on_two_disks) in (0..60).step_by(every).flat_map(|cut| [(cut, false), (cut, true)]) {
        let mut was_whole = false;
        for after in 0.. {
            let _ = std::fs::remove_dir_all(&place.0);
            place.install(&[("start.sh", "one"), ("save.dat", "new game")]);
            place.play("save.dat", "forty hours", 40);
            place.play("saves/one", "own one", 40);
            ON_TWO_DISKS.set(on_two_disks);
            was_whole = cut_short(&place, &[("start.sh", "two"), ("save.dat", "new game")], cut);
            let game = place.game();
            let happened = std::rc::Rc::new(Cell::new(false));
            let happens = happened.clone();
            let (fresh, brought) = place.unpacked(&[("start.sh", "three"), ("save.dat", "new game")]);
            THEN.set(Some((
                after,
                Box::new(move || {
                    happens.set(true);
                    let read = |name: &str| std::fs::read_to_string(game.join(name)).unwrap_or_default();
                    if ["one", "two", "three"].contains(&read("start.sh").as_str()) {
                        let saves = [read("save.dat"), read("saves/one")];
                        assert_eq!(saves, ["forty hours", "own one"], "cut at {cut}, at {after}, {on_two_disks}");
                    }
                }),
            )));
            put_in_place(&fresh, &place.game(), brought, &starts).unwrap();
            THEN.set(None);
            ON_TWO_DISKS.set(false);
            assert_eq!([place.read("start.sh"), place.read("save.dat")], ["three", "forty hours"]);
            assert!(!place.all().iter().any(|file| file.contains(START_HELD) || file.contains("start.sh (")));
            if !happened.get() {
                break;
            }
        }
        cuts += 1;
        if was_whole && on_two_disks {
            break;
        }
    }
    assert!(cuts > 10 / every, "{cuts}");
}

/// Cut short anywhere, there is something that starts the game, and it is not mistaken for it.
#[test]
fn what_starts_a_game_is_never_gone() {
    let place = Place::new("never-gone");
    let stands_in = stand_in(BESIDE_IT, "");
    let holds = |after: u32| {
        THEN.set(Some((after, Box::new(|| std::panic::resume_unwind(Box::new(()))))));
        let game = place.game();
        let _ = std::panic::catch_unwind(|| hold_the_start(&game));
        THEN.set(None);
    };
    for (one, two) in [(0, 0), (0, 1), (0, 9), (1, 0), (1, 1), (9, 0), (9, 9)] {
        let _ = std::fs::remove_dir_all(place.game());
        place.install(&[("start.sh", "one")]);
        for after in [one, two] {
            holds(after);
            let what = [place.read("start.sh"), place.read(START_HELD)];
            assert!(what[0] == "one" || (what[0] == stands_in && what[1] == "one"), "{one} {two} {what:?}");
        }
        if place.read("start.sh") == stands_in {
            write(&place.game().join("start.sh"), "exec ./.crumpet-start, as another version says it");
            holds(9);
        }
        let_it_start(&place.game()).unwrap();
        assert_eq!(place.read("start.sh"), "one", "{one} {two}");
        assert!(!is_there(&place.game().join(START_HELD)) && !is_there(&place.game().join(START_COMING)));
    }
}

/// It is compared with what will start the game, not with what stands in for that.
#[test]
fn a_start_that_is_the_same_as_the_new_one_is_not_kept_beside_it() {
    let place = Place::new("same-start");
    place.install(&[("start.sh", "one")]);
    place.play("start.sh", "two", 40);
    let kept = place.install(&[("start.sh", "two")]);
    assert!(kept.parts.is_empty() && kept.beside.is_empty(), "{kept:?}");
    assert!(!place.all().iter().any(|file| file.contains("start.sh (")), "{:#?}", place.all());
}

/// What stands in for `start.sh` meanwhile says to wait, and starts the game where the update
/// was cut short and nobody goes on with it.
#[cfg(target_os = "linux")]
#[test]
fn what_stands_in_for_the_start_starts_a_game_whose_update_was_cut_short() {
    use std::os::unix::fs::PermissionsExt;
    let place = Place::new("stand in's");
    let (fresh, brought) = place.unpacked(&[("start.sh", "#!/bin/sh\necho \"plays $1\"\n")]);
    std::fs::set_permissions(fresh.join("start.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    brought.write_with(&place.game(), &fresh).unwrap();
    hold_the_start(&fresh).unwrap();
    std::fs::rename(&fresh, place.game()).unwrap();
    let start = || {
        let out =
            std::process::Command::new(place.game().join("start.sh")).arg("a b").current_dir("/").output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stdout).to_string())
    };
    let turn = crumpet_fetch::turn::Turn::now(&place.game()).unwrap();
    assert!(turn.is_held());
    assert_eq!(start(), (false, String::new()));
    // The folder can be a link, and there can be one to it.
    let link = place.0.join("a link");
    std::os::unix::fs::symlink(place.game(), &link).unwrap();
    let through = std::process::Command::new(link.join("start.sh")).output().unwrap();
    assert!(!through.status.success() && through.stdout.is_empty(), "{through:?}");
    assert!(!is_there(&place.0.join("a link.lock")));
    let other = place.0.join("other disk");
    std::fs::rename(place.game(), &other).unwrap();
    std::os::unix::fs::symlink(&other, place.game()).unwrap();
    assert_eq!(start(), (false, String::new()));
    std::fs::remove_file(place.game()).unwrap();
    std::fs::rename(&other, place.game()).unwrap();
    // A system that has no `flock` cannot say, and starts it.
    let tools = place.0.join("tools");
    std::fs::create_dir(&tools).unwrap();
    for tool in ["sh", "dirname"] {
        let real = [format!("/bin/{tool}"), format!("/usr/bin/{tool}")].into_iter().find(|at| Path::new(at).is_file());
        std::os::unix::fs::symlink(real.unwrap(), tools.join(tool)).unwrap();
    }
    let without = std::process::Command::new(place.game().join("start.sh")).env("PATH", &tools).output().unwrap();
    assert!(without.status.success(), "{without:?}");
    drop(turn);
    assert_eq!(start(), (true, "plays a b\n".to_string()));
    // And the next update knows it for what it is.
    let kept = place.install(&[("start.sh", "two")]);
    assert!(kept.parts.is_empty() && kept.beside.is_empty(), "{kept:?}");
    assert_eq!(place.read("start.sh"), "two");
}

/// A copy that was cut short is thrown away where what it is a copy of is there, and only then.
#[test]
fn all_there_is_of_a_save_is_not_thrown_away_as_half_a_copy() {
    let place = Place::new("coming");
    place.install(&[("run", "one")]);
    place.play("saves/one", "forty hours", 1);
    for (name, text) in [(COMING, "forty"), (".crumpet-coming-1", ""), (".crumpet-coming-2", "all there is")] {
        place.play(&format!("saves/{name}"), text, 2);
    }
    let kept = place.install(&[("run", "two")]);
    assert_eq!(place.all(), ["7/run=two", "7/saves/one=forty hours", "7/saves/saved 1 (older)=all there is"]);
    assert_eq!(kept.beside, [place.game().join("saves/saved 1 (older)")]);
}

/// Copied between two disks: until all of a save is there, nothing has its name.
#[test]
fn half_a_save_never_has_its_name() {
    let mut seen = false;
    for step in 0..30 {
        let place = Place::new("half-save");
        write(&place.0.join("from/save.dat"), "forty hours");
        std::fs::create_dir_all(place.game()).unwrap();
        let (coming, name) = (place.game().join(COMING), place.game().join("save.dat"));
        let was_coming = std::rc::Rc::new(Cell::new(false));
        let is_coming = was_coming.clone();
        THEN.set(Some((step, Box::new(move || is_coming.set(is_there(&coming) && !is_there(&name))))));
        ON_TWO_DISKS.set(true);
        assert!(move_over(&place.0.join("from/save.dat"), &place.game().join("save.dat")));
        ON_TWO_DISKS.set(false);
        THEN.set(None);
        seen |= was_coming.get();
        assert_eq!(place.all(), ["7/save.dat=forty hours"]);
    }
    assert!(seen, "it was never there under the other name");
    // What cannot be put under its name is not left lying about, and stays where it was.
    let place = Place::new("half-left");
    write(&place.0.join("from"), "forty hours");
    write(&place.game().join("to/in the way"), "a folder");
    ON_TWO_DISKS.set(true);
    assert!(!move_over(&place.0.join("from"), &place.game().join("to")));
    ON_TWO_DISKS.set(false);
    assert_eq!(place.all(), ["7/to/in the way=a folder", "from=forty hours"]);
}

/// Of a folder that is copied, one file goes away just then, or the folder itself, or something
/// else has the name it would get: not all of it was moved, and that is said.
#[test]
fn a_folder_of_which_a_part_could_not_be_copied_is_not_called_moved() {
    type Fault = fn(&Path, &Path);
    let faults: [Fault; 3] = [
        |from, _| std::fs::remove_file(from.join("two")).unwrap(),
        |from, _| std::fs::remove_dir_all(from).unwrap(),
        |_, to| write(&to.join("in the way"), ""),
    ];
    for (number, fault) in faults.into_iter().enumerate() {
        let place = Place::new("part");
        let (from, to) = (place.0.join("from"), place.0.join("to"));
        write(&from.join("one"), "one");
        write(&from.join("two"), "two");
        // (Before anything is read: the file is there still when the folder is.)
        let (gone, new) = (from.clone(), to.clone());
        THEN.set(Some((u32::from(number == 0), Box::new(move || fault(&gone, &new)))));
        ON_TWO_DISKS.set(true);
        let moved = move_over(&from, &to);
        ON_TWO_DISKS.set(false);
        assert!(THEN.take().is_none() && !moved, "{number}");
    }
}

/// No room in the name for what is put behind it, and the game brought one of its own.
#[test]
fn a_save_with_too_long_a_name_is_left_where_it_was_and_said() {
    let place = Place::new("long");
    let long = "s".repeat(240);
    place.install(&[("run", "one"), (&long, "came")]);
    place.play(&long, "forty hours", 4);
    let kept = place.install(&[("run", "two"), (&long, "came")]);
    let old = place.0.join("7.replaced");
    assert_eq!(kept.left, [old.as_path()]);
    assert_eq!(std::fs::read_to_string(old.join(&long)).unwrap(), "forty hours");
    // Also at the next one, which has no better place for it.
    let aside = place.0.join("7.kept-1");
    assert_eq!(place.install(&[("run", "three"), (&long, "came")]).left, [aside.as_path()]);
    assert_eq!(std::fs::read_to_string(aside.join(&long)).unwrap(), "forty hours");
}

#[test]
fn what_cannot_be_looked_at_is_taken_for_the_persons() {
    let place = Place::new("not-read");
    place.install(&[("run", "one"), ("a/b/c", "one")]);
    let version = Version::of(&place.0, None);
    assert!(version.holds_theirs(Path::new("not there")));
    let game = place.game();
    assert!(!Version::of(&game, None).holds_theirs(Path::new("a")));
    place.play("a/b/own", "theirs", 1);
    assert!(Version::of(&game, None).holds_theirs(Path::new("a")), "also in a folder in a folder");
    // (Whoever is not root cannot read this one.)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let (one, other) = (game.join("one"), game.join("other"));
        write(&one, "this");
        write(&other, "that");
        std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o000)).unwrap();
        assert!(!is_same(&one, &other) && !begins_with(&other, &one));
    }
}

/// "(came with the game)": one at most, and not thrown away once the person plays into it.
#[test]
fn a_file_put_aside_that_was_played_into_is_the_persons() {
    let place = Place::new("aside");
    let version: Files = &[("run", "one"), ("save.dat", "new game")];
    place.install(version);
    place.play("save.dat", "forty hours", 4);
    place.install(version);
    place.play("save.dat (came with the game)", "one minute", 5);
    place.install(version);
    assert!(place.all().iter().any(|file| file.ends_with("=one minute")), "{:?}", place.all());
    place.install(&[("run", "two")]);
    assert!(place.all().iter().any(|file| file.ends_with("=one minute")), "{:?}", place.all());
    assert_eq!(place.read("save.dat"), "forty hours");
}

/// An archive can hold anything by the names that are used here.
#[cfg(unix)]
#[test]
fn what_a_game_has_by_the_names_used_here_leads_nowhere() {
    let place = Place::new("names");
    let outside = place.0.join("outside");
    write(&outside, "not to be touched");
    let odd = |text: &str| {
        let (fresh, brought) = place.unpacked(&[("run", text), (".crumpet-files/a", "a folder"), ("two\nlines", text)]);
        std::os::unix::fs::symlink(&outside, fresh.join(LIST_COMING)).unwrap();
        std::os::unix::fs::symlink(&outside, fresh.join(COMING)).unwrap();
        put_in_place(&fresh, &place.game(), brought, &starts).unwrap()
    };
    ON_TWO_DISKS.set(true);
    odd("one");
    place.play("save.dat", "forty hours", 1);
    odd("two");
    let kept = odd("three");
    ON_TWO_DISKS.set(false);
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "not to be touched");
    assert!(Brought::of(&place.game()).1);
    assert_eq!([place.read("two\nlines"), place.read("save.dat")], ["three", "forty hours"]);
    assert!(kept.left.is_empty() && !is_there(&place.game().join("two\nlines (older)")));
}

/// Deleted half way, an old folder says nothing any more; one of the game's files left in it by
/// then is no save.
#[test]
fn an_old_version_deleted_half_way_is_not_looked_at_again() {
    let place = Place::new("finished");
    place.install(&[("run", "one"), ("save.dat", "new game")]);
    place.play("save.dat", "forty hours", 1);
    let finished = place.0.join("7.finished");
    write(&finished.join("save.dat"), "what is left of the version before");
    let seen = std::rc::Rc::new(Cell::new(0));
    for step in 0..12 {
        let (fresh, brought) = place.unpacked(&[("run", "two"), ("save.dat", "new game")]);
        let (there, seen) = (finished.clone(), seen.clone());
        let old = place.0.join("7.replaced");
        THEN.set(Some((step, Box::new(move || seen.set(seen.get() + u32::from(is_there(&there) && !is_there(&old)))))));
        put_in_place(&fresh, &place.game(), brought, &starts).unwrap();
        THEN.set(None);
        assert!(!is_there(&finished) && place.read("save.dat") == "forty hours");
    }
    assert!(seen.get() > 0, "it is given that name before it is deleted");
}

/// Anything, in any order, cut anywhere: whatever the person wrote is somewhere, once each.
#[test]
fn nothing_the_person_wrote_is_lost_whatever_happens_in_whatever_order() {
    let given = |name: &str, or: u64| std::env::var(name).ok().and_then(|said| said.parse().ok()).unwrap_or(or);
    let mut seed = given("CARRIED_SEED", 7);
    let mut any = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) % below
    };
    let names = ["a", "b", "a/c", "a/d", "b/c", "b/e/f", "e", "e/a", "g", "g/h/i"];
    let texts = ["g1", "g2", "g3", "#!g", ""];
    let memory = Path::new("/dev/shm");
    let disk = if memory.is_dir() { memory.to_path_buf() } else { std::env::temp_dir() };
    for round in 0..given("CARRIED_ROUNDS", 600 / u64::from(EVERY)) {
        let place = Place::on(&disk, "any");
        ON_TWO_DISKS.set(any(3) == 0);
        let mut told = Vec::new();
        for turn in 0..5 {
            // A version whose names do not clash.
            let mut files: Vec<(&str, &str)> = vec![("run", "run"), (GAME_INFO, ["1", "2", "3", "4", "5"][turn])];
            for name in names {
                let within = |one: &str, other: &str| one.starts_with(&format!("{other}/"));
                let clash = files.iter().any(|(had, _)| within(name, had) || within(had, name));
                if !clash && any(2) == 0 {
                    files.push((name, texts[any(5) as usize]));
                }
            }
            // Now and then all of it in a folder, called after the version or not.
            let within = ["", "", "G-1/", "G-2/"][any(4) as usize];
            let placed: Vec<(String, &str)> = files
                .iter()
                .map(|(name, text)| {
                    (if *name == GAME_INFO { name.to_string() } else { format!("{within}{name}") }, *text)
                })
                .collect();
            let files: Vec<(&str, &str)> = placed.iter().map(|(name, text)| (name.as_str(), *text)).collect();
            // (What is left in an old folder that was found empty of theirs is there twice, and one
            // of the two may be written over by themselves.)
            let theirs = || -> Vec<String> {
                let there = place.all().into_iter().filter(|file| !file.starts_with("7.finished/"));
                let texts = there.filter_map(|file| Some(file.split_once('=')?.1.to_string()));
                texts.filter(|text| text.contains("their")).collect()
            };
            let (was, before) = (place.all(), theirs());
            let cut = any(30) as u32;
            let how = any(5);
            told.push(format!("install {files:?} cut at {cut} in way {how}"));
            match how {
                // (An older Crumpet does what it did: it is only asked not to confuse the newer one,
                // and may lose what the game brought and the person changed.)
                0 if before.is_empty() => {
                    if !is_there(&place.0.join("7.replaced")) {
                        install_as_0_14(&place, &files);
                    }
                }
                1 | 2 => drop(cut_short(&place, &files, cut)),
                _ => drop(place.install(&files)),
            }
            let after = theirs();
            let was = &was;
            for text in &before {
                assert!(after.contains(text), "{round}: lost {text}: {told:#?} {was:#?} {:#?}", place.all());
            }
            if !is_there(&place.game()) {
                continue;
            }
            for number in 0..any(4) {
                let name = names[any(10) as usize];
                let name = &format!("{}{name}", ["", within][any(2) as usize]);
                let file = place.game().join(name);
                let start = if any(4) == 0 { "#!" } else { "" };
                let text = format!("{start}their {turn} {number}");
                if is_folder(&file) || file.ancestors().skip(1).any(Path::is_file) {
                    continue;
                }
                place.play(name, &text, any(50));
                told.push(format!("play {name}={text}"));
            }
        }
        let kept = place.install(&[("run", "last")]);
        ON_TWO_DISKS.set(false);
        let beside = std::fs::read_dir(&place.0).unwrap().count();
        assert!(beside == 1 && kept.left.is_empty(), "{round}: {beside} {kept:?} {told:#?}");
        assert!(!place.all().iter().any(|file| file.contains(COMING)), "{round}: {told:#?} {:#?}", place.all());
    }
}

/// A program that is running has its files in the folder that would go.
#[cfg(target_os = "linux")]
#[test]
fn a_game_is_not_updated_while_it_runs() {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let place = Place::new("runs");
    place.install(&[("run", "one")]);
    // Its own program, one that works in its folder, and one that is told to run something in it,
    // as Proton is; also where the folder is on another disk and there is a link to it.
    let sleep = ["/bin/sleep", "/usr/bin/sleep"].into_iter().find(|sleep| Path::new(sleep).is_file()).unwrap();
    let own = place.game().join("own-sleep");
    std::fs::copy(std::fs::canonicalize(sleep).unwrap(), &own).unwrap();
    let other = place.0.join("other");
    std::fs::rename(place.game(), &other).unwrap();
    std::os::unix::fs::symlink(&other, place.game()).unwrap();
    let told = |file: &Path| {
        let mut shell = Command::new("sh");
        shell.args(["-c", "read wait"]).arg(file);
        shell
    };
    let mut works = Command::new(sleep);
    works.arg("60").current_dir(place.game());
    let mut runs = Command::new(&own);
    // (Some systems' `sleep` is one program with many others, told by its name.)
    runs.arg0("sleep").arg("60").current_dir("/");
    let ways = [works, runs, told(&place.game().join("game.exe")), told(&other.join("game.exe"))];
    for (number, mut way) in ways.into_iter().enumerate() {
        let mut running = way.stdin(Stdio::piped()).stderr(Stdio::null()).spawn().expect("it starts");
        // (The system says what a program was told only a moment after it has begun.)
        let begun = std::time::Instant::now();
        while !in_use(&place.game()) && begun.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let (fresh, brought) = place.unpacked(&[("run", "two")]);
        let update = put_in_place(&fresh, &place.game(), brought, &starts);
        let still_runs = running.try_wait().unwrap().is_none();
        let _ = running.kill();
        running.wait().unwrap();
        assert!(still_runs, "{number}: it did not run at all");
        assert!(update.unwrap_err().to_string().contains("Close the game first"), "{number}");
        assert_eq!(place.read("run"), "one");
    }
    assert!(!in_use(&place.game()));
}

/// An old version with these files and then a new one, and what is in the new one after that.
/// What the person has in the old one is marked with a "*". Each file holds "old", "theirs" or
/// "new". The first of each starts it, or that is not `known`.
fn moved(tag: &str, known: bool, old: &[&str], new: &[&str]) -> Vec<String> {
    let place = Place::new(tag);
    let version = |files: &[&str], text: &str| {
        let files: Vec<_> = files.iter().filter(|name| !name.starts_with('*')).map(|name| (*name, text)).collect();
        let (fresh, brought) = place.unpacked(&files);
        let program = |of: &Path| {
            let programs = [old[0], new[0]].map(PathBuf::from);
            programs.into_iter().find(|program| known && of.join(program).is_file())
        };
        let kept = put_in_place(&fresh, &place.game(), brought, &program).unwrap();
        assert!(kept.left.is_empty(), "{tag}");
    };
    version(old, "old");
    for (hours, name) in old.iter().enumerate().filter_map(|(at, name)| Some((at as u64, name.strip_prefix('*')?))) {
        place.play(name, "theirs", hours);
    }
    version(new, "new");
    place.all().iter().map(|file| file.trim_start_matches("7/").to_string()).collect()
}

#[test]
fn what_was_saved_goes_where_the_program_went() {
    for (tag, old, new, wanted) in [
        // Beside the folder of the program, in the folder called after the version.
        (
            "around",
            &["G-1.0/bin/play", "*G-1.0/saves/one", "read.me"][..],
            &["G-1.1/bin/play", "read.me"][..],
            &["G-1.1/bin/play=new", "G-1.1/saves/one=theirs", "read.me=new"][..],
        ),
        ("around-out", &["G/bin/play", "*G/saves/one"], &["bin/play"], &["bin/play=new", "saves/one=theirs"]),
        ("around-in", &["bin/play", "*saves/one"], &["G/bin/play"], &["G/bin/play=new", "G/saves/one=theirs"]),
        // What the game still brings where it was is not kept a second time.
        (
            "in-place",
            &["play", "data/a.pak", "*data/one"],
            &["bin/play", "data/a.pak"],
            &["bin/data/one=theirs", "bin/play=new", "data/a.pak=new"],
        ),
        ("all-in-place", &["play", "data/a.pak"], &["bin/play", "data/a.pak"], &["bin/play=new", "data/a.pak=new"]),
        // And one that the person played into is theirs where the game reads it.
        (
            "played-in-place",
            &["play", "a.ini", "*a.ini", "data/b.ini", "*data/b.ini"],
            &["bin/play", "a.ini", "bin/data/b.ini"],
            &[
                "a.ini (came with the game)=new",
                "a.ini=theirs",
                "bin/data/b.ini (came with the game)=new",
                "bin/data/b.ini=theirs",
                "bin/play=new",
            ],
        ),
        // What was just moved to where another was is no part of the new version.
        (
            "one-up",
            &["a/b/c/play", "*a/b/c/b/one", "*a/b/one"],
            &["a/play"],
            &["a/b/one=theirs", "a/one=theirs", "a/play=new"],
        ),
        // What a Mac put beside them is nobody's.
        ("mac", &["G-1/play", "__MACOSX/G-1/._play"], &["G-2/play"], &["G-2/play=new"]),
    ] {
        assert_eq!(moved(tag, true, old, new), wanted, "{tag}");
    }
}

#[test]
fn what_has_its_name_taken_is_kept_under_another() {
    for (tag, known, old, new, wanted) in [
        // A folder, where the new version has a file, and the other way round.
        (
            "file",
            true,
            &["play", "*one/save"][..],
            &["play", "one"][..],
            &["one (older)/save=theirs", "one=new", "play=new"][..],
        ),
        ("folder", true, &["play", "*one"], &["play", "one/a"], &["one (older)=theirs", "one/a=new", "play=new"]),
        // The name of the old folder is that of a file now, and nothing is known of what starts it.
        ("unknown", false, &["G/G", "*G/saves/one"], &["G", "a.pak"], &["G=new", "a.pak=new", "saves/one=theirs"]),
    ] {
        assert_eq!(moved(tag, known, old, new), wanted, "{tag}");
    }
}

/// What starts the game is the new version's, also where it does not look like a program; and what
/// is found under the name of a copy is said to be where it went.
#[test]
fn a_game_in_a_folder_called_after_its_version_starts_and_loses_nothing() {
    let place = Place::new("called-after");
    place.install(&[("G-1/run", "one"), ("G-1/saves/README", "saves go here")]);
    place.play("G-1/run", "changed", 1);
    place.play(&format!("G-1/saves/{COMING}"), "all there is", 1);
    place.play(&format!("G-1/more/{COMING}"), "of another", 1);
    let kept = place.install(&[("G-2/run", "two"), ("G-2/saves/README", "saves go here")]);
    let wanted = [
        "7/G-2/more/saved 1 (older)=of another",
        "7/G-2/run (older)=changed",
        "7/G-2/run=two",
        "7/G-2/saves/README=saves go here",
        "7/G-2/saves/saved 1 (older)=all there is",
    ];
    assert_eq!(place.all(), wanted);
    let game = place.game().join("G-2");
    assert_eq!(kept.parts, [game.join("run (older)")]);
    let mut beside = kept.beside;
    beside.sort();
    assert_eq!(beside, [game.join("more/saved 1 (older)"), game.join("saves/saved 1 (older)")]);
}

/// Two of the person's own that come to the same place.
#[test]
fn of_two_saves_from_two_folders_the_newest_is_read() {
    for (inner, outer) in [(1, 2), (2, 1)] {
        let place = Place::new("two");
        place.install(&[("G-1/run", "one")]);
        place.play("G-1/saves/one", "inner", inner);
        place.play("saves/one", "outer", outer);
        place.install(&[("run", "two")]);
        let (newest, other) = if inner > outer { ("inner", "outer") } else { ("outer", "inner") };
        assert_eq!(
            place.all(),
            ["7/run=two".to_string(), format!("7/saves/one (older)={other}"), format!("7/saves/one={newest}")]
        );
    }
}

/// The person moved the game's folder to another disk and left a link: nothing is taken out of
/// there as if it lay in the game's.
#[cfg(unix)]
#[test]
fn nothing_is_moved_through_a_link() {
    let root = std::env::temp_dir().join(format!("crumpet-carried-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for folder in ["old", "new/G", "elsewhere"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    for file in ["new/G/play", "elsewhere/play", "elsewhere/one"] {
        std::fs::write(root.join(file), "a").unwrap();
    }
    std::os::unix::fs::symlink(root.join("elsewhere"), root.join("old/G")).unwrap();
    let (old, new) = (root.join("old"), root.join("new"));
    let version = |folder| Version::of(folder, Some(PathBuf::from("G/play")));
    assert!(!carry_over(version(&old), version(&new)).left);
    assert!(root.join("elsewhere/one").is_file());
    assert!(std::fs::read_link(new.join("G (older)")).is_ok(), "the link itself is kept");
    let _ = std::fs::remove_dir_all(&root);
}
