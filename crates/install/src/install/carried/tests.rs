use super::super::gog::{put_in_place, Kept};
use super::*;
use std::cell::{Cell, RefCell};

type Happening = Box<dyn FnOnce()>;

thread_local! {
    /// What happens after so many steps from now.
    static THEN: RefCell<Option<(u32, Happening)>> = const { RefCell::new(None) };
    static ON_TWO_DISKS: Cell<bool> = const { Cell::new(false) };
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
            brought.add(&file, sum_of(&file).unwrap()).unwrap();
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
    assert_eq!(kept.said("Done."), "Done.", "it is where it was, and there is nothing to say");
    // Again and again, and each time there is one of the game's beside it and not one more.
    place.install(new);
    place.install(new);
    assert_eq!(place.all(), wanted);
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
        assert!(said.contains("Two versions of something you saved were kept"), "{said}");
        assert!(said.contains("save.dat (older)"), "{said}");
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
    assert!(kept.said("Done.").contains("Two versions of 2 things you saved were kept"), "{}", kept.said("Done."));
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

/// A game unpacked by Crumpet Fetch 0.13 or before: there is only the time to go by.
#[test]
fn what_was_changed_after_unpacking_is_kept_where_nothing_was_written_down() {
    let place = Place::new("no-list");
    place.install(&[("run", "one"), ("a.pak", "one"), ("save.dat", "new game"), ("b.pak", "one")]);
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
        &[("run", "two"), ("a.pak", "two"), ("b.pak", "two"), ("save.dat", "none"), ("config.ini", "none")];
    let kept = place.install(new);
    let wanted = [
        "7/a.pak=two",
        "7/b.pak=two",
        "7/config.ini (older)=their settings",
        "7/config.ini=none",
        "7/own.dat=theirs",
        "7/run=two",
        "7/save.dat (older)=forty hours",
        "7/save.dat=none",
    ];
    assert_eq!(place.all(), wanted);
    assert_eq!(kept.beside.len(), 2);
}

/// Half a list would make the other half of the game the person's.
#[test]
fn a_list_that_is_not_whole_is_none() {
    let place = Place::new("half");
    place.install(&[("run", "one"), ("a.pak", "one")]);
    let list = place.game().join(LIST);
    let whole = std::fs::read_to_string(&list).unwrap();
    assert!(Brought::of(&place.game()).is_some());
    for broken in [&whole[..whole.trim_end().rfind('\n').unwrap() + 1], "", "files 1\n", "files 1\nx y z a\n"] {
        std::fs::write(&list, broken).unwrap();
        assert!(Brought::of(&place.game()).is_none(), "{broken}");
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
    assert_eq!(said, format!("Done. Not everything you saved could be moved: the rest is still in {}.", old.display()));
    // The second time it is put aside, and is said to be there; after that it is not in the way.
    let kept = place.install(&[("run", "two")]);
    let aside = place.0.join("7.kept-1");
    assert_eq!(kept.left, [aside.as_path()]);
    assert!(std::fs::read_link(&aside).is_ok() && !is_there(&old));
    assert_eq!(place.read("run"), "two");
    assert!(place.install(&[("run", "three")]).left.is_empty());
    assert!(is_there(&aside), "and nobody deletes it");
    // Where the disk is back by then, what is there is brought in.
    std::fs::rename(&aside, &old).unwrap();
    write(&away.join("save.dat"), "forty hours");
    assert!(place.install(&[("run", "four")]).left.is_empty());
    assert_eq!(place.read("save.dat"), "forty hours");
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

/// Every moment an update can be cut short at, once or twice, with the game played in between
/// or not, and with the folders on one disk or on two.
#[test]
fn an_update_cut_short_anywhere_and_done_again_loses_nothing() {
    let first: Files =
        &[("run", "one"), ("save.dat", "new game"), ("tool", "#!one"), ("old/a", "one"), ("lib/a", "one")];
    let second: Files =
        &[("run", "two"), ("save.dat", "new game"), ("tool", "#!two"), ("lib/a", "two"), ("ini", "two")];
    let third: Files =
        &[("run", "three"), ("save.dat", "newer"), ("tool", "#!three"), ("lib/a", "three"), ("ini", "three")];
    // (Hundreds of installs, each written through to the disk: in memory, where there is that.)
    let memory = Path::new("/dev/shm");
    let disk = if memory.is_dir() { memory.to_path_buf() } else { std::env::temp_dir() };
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
            let is_kept = |text: &&str| place.all().iter().any(|file| file.ends_with(&format!("={text}")));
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
            assert!(theirs.iter().all(is_kept), "of {theirs:?}: {what}");
            assert!(kept.left.is_empty() && all.iter().all(|file| file.starts_with("7/")), "{what}");
            assert_eq!(std::fs::read_dir(&place.0).unwrap().count(), 1, "{what}");
            assert!(!all.iter().any(|file| file.contains(COMING)), "{what}");
            assert_eq!(
                [place.read("run"), place.read("lib/a"), place.read("tool")],
                ["three", "three", "#!three"],
                "{what}"
            );
            // The newest is the one that is read.
            assert_eq!(place.read("save.dat"), newest, "{what}");
            assert_eq!(place.read("ini"), "settings", "{what}");
            // (The second cut at every fourth step, and at other ones after each first.)
            then += 4;
            if second_whole {
                (from, then) = (from + 1, (from + 1) % 4);
            }
            if second_whole && first_whole {
                break;
            }
        }
    }
    assert!(tried > 150, "{tried}");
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
    version("two");
    assert_eq!(std::fs::read_link(place.game().join("save.dat")).unwrap(), synced);
    assert_eq!(place.read("save.dat (came with the game)"), "new game");
    assert_eq!(std::fs::read_link(place.game().join("lib")).unwrap(), Path::new("lib.1"));
    assert!(!is_there(&place.game().join("lib (older)")));
}

/// A program that is running has its files in the folder that would go.
#[cfg(target_os = "linux")]
#[test]
fn a_game_is_not_updated_while_it_runs() {
    let place = Place::new("runs");
    place.install(&[("run", "one")]);
    let mut running =
        std::process::Command::new("sleep").arg("60").current_dir(place.game()).spawn().expect("sleep starts");
    let (fresh, brought) = place.unpacked(&[("run", "two")]);
    let refused = put_in_place(&fresh, &place.game(), brought, &starts);
    running.kill().unwrap();
    running.wait().unwrap();
    assert!(refused.unwrap_err().to_string().contains("Close the game first"));
    assert_eq!(place.all(), ["7/run=one"]);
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
