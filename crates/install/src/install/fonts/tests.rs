use super::*;
use sha2::Digest;
use std::sync::Mutex;

/// The registry with one font of these files, each with what is in it.
struct Registry(Vec<(&'static str, &'static str)>, bool);

fn sum(text: &str) -> String {
    crumpet_fetch::http::hex(&sha2::Sha256::digest(text.as_bytes()))
}

impl Http for Registry {
    fn get(&self, url: &str) -> Result<String> {
        assert_eq!(url, files_at("harbor"));
        let files = self.0.iter().map(|(name, text)| {
            serde_json::json!({"sha256": sum(text), "filename": name, "size": text.len(), "type": "static", "fontVersion": "1"})
        });
        let licence = serde_json::json!({"id": "OFL-1.1", "text": "Use it for anything."});
        Ok(serde_json::json!({"family": "Harbor", "license": licence, "sources": files.collect::<Vec<_>>()})
            .to_string())
    }
    fn download(&self, url: &str, to: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        let (_, text) = self.0.iter().find(|(_, text)| url.contains(&sum(text))).unwrap();
        let text = if self.1 { "something else" } else { text };
        std::fs::write(to, text)?;
        if !progress(text.len() as u64, None) {
            return Err(Error::Cancelled);
        }
        Ok(sum(text))
    }
}

fn place(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crumpet-font-install-{test}-{}", std::process::id())).join("fonts");
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_font_goes_into_a_folder_of_its_own_with_its_licence() {
    let place = place("whole");
    let left = Mutex::new(Vec::new());
    let leaving = |folder: &Path| left.lock().unwrap().push(folder.to_path_buf());
    let mut last = (0, None);
    let font = Registry(vec![("Harbor-Bold.ttf", "bold"), ("Harbor-Regular.ttf", "regular")], false);
    let mut progress = |so_far, total| {
        last = (so_far, total);
        true
    };
    let folder = install_in(&font, &place, &files_at("harbor"), &mut progress, &leaving).unwrap();
    assert_eq!(folder, place.join("crumpet").join("harbor"));
    assert!(is_font(&folder) && !is_font(&place) && !is_font(&folder.join("Harbor-Bold.ttf")));
    assert_eq!(names(&folder), ["Harbor-Bold.ttf", "Harbor-Regular.ttf", "LICENSE.txt"]);
    assert_eq!(std::fs::read_to_string(folder.join("LICENSE.txt")).unwrap(), "Use it for anything.");
    assert_eq!(last, (11, Some(11)), "of all its files together");
    assert!(left.lock().unwrap().is_empty());

    // A newer version takes its place: a file it has no more is gone.
    let newer = Registry(vec![("Harbor-Regular.ttf", "newer")], false);
    install_in(&newer, &place, &files_at("harbor"), &mut |_, _| true, &leaving).unwrap();
    assert_eq!(names(&folder), ["Harbor-Regular.ttf", "LICENSE.txt"]);
    assert_eq!(*left.lock().unwrap(), [folder]);
    assert_eq!(names(&place.join("crumpet")), ["harbor"], "nothing is left beside it");
}

#[test]
fn a_font_that_did_not_come_whole_changes_nothing() {
    let place = place("spoiled");
    let whole = Registry(vec![("Harbor-Regular.ttf", "regular")], false);
    let folder = install_in(&whole, &place, &files_at("harbor"), &mut |_, _| true, &|_| {}).unwrap();
    let another = Registry(vec![("Harbor-Regular.ttf", "newer")], true);
    let why = install_in(&another, &place, &files_at("harbor"), &mut |_, _| true, &|_| {}).unwrap_err();
    assert!(matches!(why, Error::DigestMismatch { .. }), "{why:?}");
    let stopped = install_in(&whole, &place, &files_at("harbor"), &mut |_, _| false, &|_| {}).unwrap_err();
    assert!(matches!(stopped, Error::Cancelled));
    assert_eq!(std::fs::read_to_string(folder.join("Harbor-Regular.ttf")).unwrap(), "regular");
    assert_eq!(names(&place.join("crumpet")), ["harbor"]);
    for not in [
        "https://x.example/v1/registry/families/harbor/sources",
        "https://api.fontsource.org/v1/registry/families/../sources",
    ] {
        assert!(install_in(&whole, &place, not, &mut |_, _| true, &|_| {}).is_err(), "{not}");
    }
}

/// Only a font's own folder, among those put there from here, is ever taken away.
#[test]
#[cfg(target_os = "linux")]
fn removing_a_font_removes_that_font() {
    let place = place("remove");
    let mut dirs = Dirs::for_current_user();
    dirs.menu = place.with_file_name("applications");
    let ours = place.join("crumpet");
    for folder in [ours.join("harbor"), ours.join("quay"), place.join("mine")] {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.ttf"), "").unwrap();
        std::fs::write(folder.join("LICENSE.txt"), "").unwrap();
    }
    for not in [place.join("mine"), ours.clone(), place.clone(), ours.join("harbor/a.ttf"), ours.join("..")] {
        assert_eq!(remove(&dirs, &not), None, "{}", not.display());
    }
    assert!(super::super::remove_placed(&dirs, &ours.join("harbor")));
    assert_eq!(names(&ours), ["quay"]);
    assert_eq!(remove(&dirs, &ours.join("harbor")), Some(false), "it is gone already");
}

/// What Windows does while a program shows the font: its folder cannot be moved, and
/// here a file in it cannot be deleted either.
#[test]
#[cfg(windows)]
fn a_font_that_is_in_use_is_replaced_all_the_same() {
    use std::os::windows::fs::OpenOptionsExt;
    const READ_ONLY_FOR_OTHERS: u32 = 1;
    let place = place("held");
    let ours = place.join("crumpet");
    let install = |text: &'static str| {
        let font = Registry(vec![("Harbor-Regular.ttf", text)], false);
        install_in(&font, &place, &files_at("harbor"), &mut |_, _| true, &|_| {}).unwrap()
    };
    let read = |folder: &Path| std::fs::read_to_string(folder.join("Harbor-Regular.ttf")).unwrap();
    let first = install("first");
    let hold = |folder: &Path| {
        let mut open = std::fs::OpenOptions::new();
        open.read(true).share_mode(READ_ONLY_FOR_OTHERS).open(folder.join("Harbor-Regular.ttf")).unwrap()
    };
    let held = hold(&first);
    let second = install("second");
    assert_eq!((second.clone(), read(&second).as_str()), (ours.join("harbor (2)"), "second"));
    assert_eq!(in_use(&ours, "harbor"), Some(second.clone()));
    // Once nothing holds it, what was left goes.
    drop(held);
    let third = install("third");
    assert_eq!((names(&ours), read(&third).as_str()), (vec!["harbor".to_string()], "third"));
    // Taken away while it is held, it is gone for whoever looks, and its files later.
    let held = hold(&third);
    assert!(retire(&third) && in_use(&ours, "harbor").is_none() && third.exists());
    drop(held);
    tidy(&ours);
    assert!(!third.exists());
}

#[test]
fn what_is_left_of_a_font_is_tidied_and_nothing_else() {
    let place = place("tidy");
    let ours = place.join("crumpet");
    for (folder, licence) in [("harbor", false), ("quay", true), (".pier.new", false)] {
        std::fs::create_dir_all(ours.join(folder)).unwrap();
        std::fs::write(ours.join(folder).join("a.ttf"), "").unwrap();
        if licence {
            std::fs::write(ours.join(folder).join("LICENSE.txt"), "").unwrap();
        }
    }
    tidy(&ours);
    assert_eq!(names(&ours), [".pier.new", "quay"]);
}

/// A registry that says a font is larger than any is, or sends more than it said.
#[test]
fn a_font_larger_than_a_font_can_be_is_not_kept() {
    struct Large(usize, u64, u64);
    impl Http for Large {
        fn get(&self, _: &str) -> Result<String> {
            let file = |n: usize| serde_json::json!({"sha256": sum("x"), "filename": format!("Harbor-{n}.ttf"), "size": self.1, "type": "static", "fontVersion": "1"});
            let licence = serde_json::json!({"id": "OFL-1.1", "text": "Use it for anything."});
            let files: Vec<_> = (0..self.0).map(file).collect();
            Ok(serde_json::json!({"family": "Harbor", "license": licence, "sources": files}).to_string())
        }
        fn download(&self, _: &str, to: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            assert!(self.2 > 0, "nothing of it is fetched");
            std::fs::write(to, "x")?;
            if progress(self.2, None) {
                Ok(sum("x"))
            } else {
                Err(Error::Cancelled)
            }
        }
    }
    let place = place("large");
    let mut asked = 0;
    let mut install = |font: Large| {
        let mut goes_on = |_, _| {
            asked += 1;
            true
        };
        install_in(&font, &place, &files_at("harbor"), &mut goes_on, &|_| {})
    };
    assert!(install(Large(MOST_FILES + 1, 1, 0)).is_err());
    assert!(install(Large(2, MOST_BYTES / 2 + 1, 0)).is_err());
    assert!(matches!(install(Large(1, 1, MOST_BYTES + 1)), Err(Error::Cancelled)), "stopped as it comes");
    assert!(install(Large(2, 1, 1)).is_ok());
    assert_eq!(asked, 2);
}
