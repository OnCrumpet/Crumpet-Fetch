use super::*;

fn everything_in(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(here) = folders.pop() {
        for entry in std::fs::read_dir(here).unwrap().flatten() {
            match entry.file_type().unwrap().is_dir() {
                true => folders.push(entry.path()),
                false => {
                    let what = std::fs::read_to_string(entry.path()).unwrap();
                    let name = entry.path().strip_prefix(folder).unwrap().to_string_lossy().replace('\\', "/");
                    found.push(format!("{name}={what}"));
                }
            }
        }
    }
    found.sort();
    found
}

/// An old version with these files, each holding "old", and a new one with "new" ones; and what
/// is in the new one once everything was moved. A program is the first file, or not `known`.
fn moved(tag: &str, known: bool, old: &[&str], new: &[&str]) -> Vec<String> {
    let root = std::env::temp_dir().join(format!("crumpet-carried-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folders = [(root.join("old"), old, "old"), (root.join("new"), new, "new")];
    for (folder, files, what) in &folders {
        for file in *files {
            let file = folder.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, what).unwrap();
        }
    }
    let [was, is] = folders.each_ref().map(|(folder, files, _)| {
        let program = known.then(|| PathBuf::from(files[0]));
        Version { folder, program }
    });
    assert!(carry_over(&was, &is), "{tag}");
    let there = everything_in(&root.join("new"));
    let _ = std::fs::remove_dir_all(&root);
    there
}

#[test]
fn what_was_saved_goes_where_the_program_went() {
    for (tag, old, new, wanted) in [
        // Beside the folder of the program, in the folder called after the version.
        (
            "around",
            &["G-1.0/bin/play", "G-1.0/saves/one", "read.me"][..],
            &["G-1.1/bin/play", "read.me"][..],
            &["G-1.1/bin/play=new", "G-1.1/saves/one=old", "read.me=new"][..],
        ),
        ("around-out", &["G/bin/play", "G/saves/one"], &["bin/play"], &["bin/play=new", "saves/one=old"]),
        ("around-in", &["bin/play", "saves/one"], &["G/bin/play"], &["G/bin/play=new", "G/saves/one=old"]),
        // What the game still brings where it was is not kept a second time.
        (
            "in-place",
            &["play", "data/a.pak", "data/one"],
            &["bin/play", "data/a.pak"],
            &["bin/data/one=old", "bin/play=new", "data/a.pak=new"],
        ),
        ("all-in-place", &["play", "data/a.pak"], &["bin/play", "data/a.pak"], &["bin/play=new", "data/a.pak=new"]),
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
            &["play", "one/save"][..],
            &["play", "one"][..],
            &["one (2)/save=old", "one=new", "play=new"][..],
        ),
        ("folder", true, &["play", "one"], &["play", "one/a"], &["one (2)=old", "one/a=new", "play=new"]),
        // Two of the person's own that come to the same place.
        (
            "two",
            true,
            &["G/play", "G/saves/one", "saves/one"],
            &["play"],
            &["play=new", "saves/one (2)=old", "saves/one=old"],
        ),
        // The name of the old folder is that of a file now, and nothing is known of what starts it.
        ("unknown", false, &["G/G", "G/saves/one"], &["G", "a.pak"], &["G=new", "a.pak=new", "saves/one=old"]),
    ] {
        assert_eq!(moved(tag, known, old, new), wanted, "{tag}");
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
    let version = |folder| Version { folder, program: Some(PathBuf::from("G/play")) };
    assert!(carry_over(&version(&old), &version(&new)));
    assert!(root.join("elsewhere/one").is_file());
    assert!(std::fs::read_link(new.join("G (2)")).is_ok(), "the link itself is kept");
    let _ = std::fs::remove_dir_all(&root);
}
