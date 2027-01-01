//! With a stand-in for Flatpak: nothing real is taken off.

use super::*;
use crumpet_fetch::error::Error;
use crumpet_fetch::model::AppSummary;
use std::cell::RefCell;
use std::path::PathBuf;

const ADD_ON: &str = "addon:github/world-of-warcraft/BigWigsMods/BigWigs";

fn entry(id: &str) -> InstalledApp {
    InstalledApp::new(&AppSummary::new(AppId::parse(id).unwrap(), "Kestrel"), "1.0", "", "", 1)
}

#[test]
fn each_app_is_taken_off_by_what_put_it_there() {
    let steam = By::Steam("steam://uninstall/10".into());
    assert_eq!(by_whom("steam:10", None), Some(steam.clone()));
    assert_eq!(by_whom("steam:10", Some(&entry("steam:10"))), Some(steam));
    let flatpak = |key: &str, store: Option<&str>, from_file| {
        Some(By::Flatpak { key: key.into(), store: store.map(String::from), from_file })
    };
    assert_eq!(by_whom("flathub:org.example.Kestrel", None), flatpak("org.example.Kestrel", None, false));
    let added = by_whom("flatpak:shop/org.example.Kestrel", None);
    assert_eq!(added, flatpak("org.example.Kestrel", Some("shop"), false));
    // What came from a page of its own, by what the library says of it.
    let github = "github:kestrel-sh/kestrel";
    assert_eq!(by_whom(github, None), None, "nothing says how it came");
    let mut kept = entry(github);
    assert_eq!(by_whom(github, Some(&kept)), Some(By::Files));
    // (Never the files of the game it is in.)
    let add_on = AppId::parse(ADD_ON).unwrap();
    assert_eq!(by_whom(ADD_ON, Some(&entry(ADD_ON))), Some(By::AddOn(add_on.clone())));
    assert_eq!(by_whom(ADD_ON, None), Some(By::AddOn(add_on)));
    kept.flatpak = "org.example.Kestrel".into();
    assert_eq!(by_whom(github, Some(&kept)), flatpak("org.example.Kestrel", None, true));
    kept.package = "apt:kestrel".into();
    let package = |id: &str, from_file| Some(By::Package { id: AppId::parse(id).unwrap(), from_file });
    assert_eq!(by_whom(github, Some(&kept)), package("apt:kestrel", true));
    // A Windows program that winget looks after, and one in the store's own folder.
    let mut winget = entry("winget:Kestrel.Kestrel");
    assert_eq!(by_whom(&winget.id, Some(&winget)), package("winget:Kestrel.Kestrel", false));
    winget.store_managed = true;
    assert_eq!(by_whom(&winget.id, Some(&winget)), Some(By::Files));
    // Scoop and Homebrew take off what they installed; a Mac app of Homebrew's list is a file.
    for own in ["scoop:main/kestrel", "brew:formula/kestrel"] {
        assert_eq!(by_whom(own, Some(&entry(own))), package(own, false));
    }
    assert_eq!(by_whom("brew:kestrel", Some(&entry("brew:kestrel"))), Some(By::Files));
    assert_eq!(by_whom("gog:7", Some(&entry("gog:7"))), Some(By::Files));
}

/// The library in memory, and whether it can be written down: the app's own copy has the
/// change either way.
struct Shelf(RefCell<Library>, std::cell::Cell<bool>);
impl Shelf {
    fn of(entries: Vec<InstalledApp>) -> Shelf {
        Shelf(RefCell::new(Library { library: entries, ..Library::default() }), true.into())
    }
    fn save(&self, change: &mut dyn FnMut(&mut Library)) -> Result<()> {
        change(&mut self.0.borrow_mut());
        match self.1.get() {
            true => Ok(()),
            false => Err(Error::Unsupported("The disk is full.".into())),
        }
    }
    fn ids(&self) -> Vec<String> {
        self.0.borrow().library.iter().map(|app| app.id.clone()).collect()
    }
}

fn dirs_in(tag: &str) -> (PathBuf, Dirs) {
    let root = std::env::temp_dir().join(format!("crumpet-away-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("apps")).unwrap();
    let dirs = Dirs {
        applications: root.join("apps"),
        menu: root.join("menu"),
        cache: root.join("cache"),
        config: root.join("config"),
        downloads: root.join("downloads"),
        flatpak: root.join("flatpak-program"),
        flatpak_roots: vec![root.join("everyones"), root.join("own")],
        ..Dirs::for_current_user()
    };
    (root, dirs)
}

#[test]
fn a_games_files_go_and_its_extra_content_leaves_the_library_with_it() {
    let (root, dirs) = dirs_in("files");
    let file = root.join("apps/Kestrel.AppImage");
    std::fs::write(&file, "").unwrap();
    let mut game = entry("gog:7");
    game.store_managed = true;
    game.path = Some(file.display().to_string());
    let mut extra = entry("gog:9");
    extra.inside = "gog:7".into();
    let shelf = Shelf::of(vec![game.clone(), extra.clone(), entry("gog:8")]);
    let take = |id: &str| files(id, &dirs, &|change| shelf.save(change)).unwrap();
    // The extra content alone: its files are among the game's.
    assert_eq!(take("gog:9"), Gone::StaysInTheGame);
    assert!(file.exists());
    shelf.save(&mut |library| library.library.push(extra.clone())).unwrap();
    assert_eq!(take("GOG:7"), Gone::Uninstalled);
    assert!(!file.exists());
    assert_eq!(shelf.ids(), ["gog:8"]);
    // Taken away by hand before: as gone as was asked.
    shelf.save(&mut |library| library.library.push(game.clone())).unwrap();
    assert_eq!(take("gog:7"), Gone::Uninstalled);
    // One the person keeps in a place of their own stays there, and one that is in no
    // library is nobody's to take.
    let own = root.join("Kestrel.AppImage");
    std::fs::write(&own, "").unwrap();
    game.store_managed = false;
    game.path = Some(own.display().to_string());
    shelf.save(&mut |library| library.library.push(game.clone())).unwrap();
    assert_eq!((take("gog:7"), take("gog:7")), (Gone::OutOfTheLibrary, Gone::OutOfTheLibrary));
    assert!(own.exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// Neither where it could not be written down nor where files stay is the app gone: it is in
/// the library as before, with its extra content, and a second try takes it off.
#[test]
fn what_could_not_be_taken_off_is_there_to_be_tried_again() {
    let (root, dirs) = dirs_in("stays");
    let folder = root.join("apps/GOG/Kestrel");
    std::fs::create_dir_all(folder.join("data")).unwrap();
    let mut game = entry("gog:7");
    game.store_managed = true;
    game.path = Some(folder.join("start.sh").display().to_string());
    let mut extra = entry("gog:9");
    extra.inside = "gog:7".into();
    let shelf = Shelf::of(vec![game, extra]);
    let take = || files("gog:7", &dirs, &|change| shelf.save(change));
    let there = || {
        let mut ids = shelf.ids();
        ids.sort();
        ids == ["gog:7", "gog:9"]
    };
    std::fs::write(folder.join("start.sh"), "").unwrap();
    shelf.1.set(false);
    assert_eq!(take().unwrap_err().to_string(), "The disk is full.");
    assert!(there() && folder.join("start.sh").exists());
    shelf.1.set(true);
    // Some of it may not be removed.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locks =
            |mode| std::fs::set_permissions(folder.join("data"), std::fs::Permissions::from_mode(mode)).unwrap();
        std::fs::write(folder.join("data/world"), "").unwrap();
        locks(0o555);
        // (Whoever may do everything is not stopped by it.)
        if std::fs::write(folder.join("data/probe"), "").is_err() {
            let why = take().unwrap_err().told("Kestrel");
            assert_eq!(why.summary, "Kestrel could not be uninstalled.");
            assert!(there() && folder.join("data/world").exists());
        }
        locks(0o755);
    }
    assert_eq!(take().unwrap(), Gone::Uninstalled);
    assert!(shelf.ids().is_empty() && !folder.exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// Stopped half way, by a power cut say, it is in the library still, and can be tried again:
/// its files go before the library is without it.
#[test]
fn it_leaves_the_library_only_once_its_files_are_gone() {
    let (root, dirs) = dirs_in("order");
    let file = root.join("apps/Kestrel.AppImage");
    std::fs::write(&file, "").unwrap();
    let mut app = entry("gog:7");
    app.store_managed = true;
    app.path = Some(file.display().to_string());
    let shelf = Shelf::of(vec![app]);
    let seen = RefCell::new(Vec::new());
    let gone = files("gog:7", &dirs, &|change| {
        seen.borrow_mut().push((shelf.ids().len(), file.exists()));
        // (Written down at first, and not any more once its files are gone.)
        shelf.1.set(seen.borrow().len() < 3);
        shelf.save(change)
    });
    assert_eq!(gone.unwrap_err().to_string(), "The disk is full.");
    assert_eq!((seen.take(), shelf.ids().len()), (vec![(1, true), (1, true), (1, false), (0, false)], 1));
    shelf.1.set(true);
    assert_eq!(files("gog:7", &dirs, &|change| shelf.save(change)).unwrap(), Gone::Uninstalled);
    assert!(shelf.ids().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// Another Crumpet app has just updated it, and this one takes that in only as it saves: the
/// new version is what goes.
#[test]
fn what_goes_is_what_the_other_app_put_there_last() {
    let (root, dirs) = dirs_in("stale");
    let [old, new] = ["apps/Kestrel-1.AppImage", "apps/Kestrel-2.AppImage"].map(|name| root.join(name));
    std::fs::write(&new, "").unwrap();
    let at = |file: &PathBuf| {
        let mut app = entry("github:kestrel-sh/kestrel");
        app.store_managed = true;
        app.path = Some(file.display().to_string());
        app
    };
    let shelf = Shelf::of(vec![at(&old)]);
    let taken_in = std::cell::Cell::new(false);
    let gone = files("github:kestrel-sh/kestrel", &dirs, &|change| {
        shelf.save(change)?;
        if !taken_in.replace(true) {
            shelf.0.borrow_mut().library = vec![at(&new)];
        }
        Ok(())
    });
    assert_eq!(gone.unwrap(), Gone::Uninstalled);
    assert!(shelf.ids().is_empty() && !new.exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// An install or update of the same app is under way, in this Crumpet app or another: it is
/// not taken off in the middle of that, whoever takes it off.
#[test]
fn nothing_is_taken_off_while_it_is_being_installed() {
    let (root, dirs) = dirs_in("busy");
    let file = root.join("apps/Kestrel.AppImage");
    std::fs::write(&file, "").unwrap();
    std::fs::create_dir_all(root.join("own/app/org.example.Kestrel")).unwrap();
    let mut app = entry("github:kestrel-sh/kestrel");
    app.store_managed = true;
    app.path = Some(file.display().to_string());
    let shelf = Shelf::of(vec![app, entry("flathub:org.example.Kestrel")]);
    let by_files = || files("github:kestrel-sh/kestrel", &dirs, &|change| shelf.save(change));
    let by_flatpak = || {
        let app = ("org.example.Kestrel", None, false);
        flatpak("flathub:org.example.Kestrel", app, &dirs, &[], &|change| shelf.save(change))
    };
    let busy = "This is being installed, updated or removed right now.";
    let by_add_on = || {
        let platform = crumpet_fetch::platform::Platform::preset("linux-x64-arch").unwrap();
        add_on(&AppId::parse(ADD_ON).unwrap(), &dirs, &platform, &|change| shelf.save(change))
    };
    let theirs = ["GitHub:kestrel-sh/kestrel", "flathub:org.example.kestrel", ADD_ON]
        .map(|id| Turn::now(&crate::carry::place_in_line(&dirs, id)).unwrap());
    assert_eq!(by_files().unwrap_err().told("Kestrel").summary, busy);
    assert_eq!(by_flatpak().unwrap_err().told("Kestrel").summary, busy);
    assert_eq!(by_add_on().unwrap_err().told("BigWigs").summary, busy);
    assert!(file.exists() && shelf.ids().len() == 2);
    drop(theirs);
    assert_eq!(by_files().unwrap(), Gone::Uninstalled);
    // (And the turn is given back.)
    assert_eq!(by_files().unwrap(), Gone::OutOfTheLibrary);
    let _ = std::fs::remove_dir_all(&root);
}

/// An AI model is among those of the app that runs it, not in the Applications folder.
#[cfg(unix)]
#[test]
fn a_model_that_cannot_go_is_in_the_library_still() {
    use std::os::unix::fs::PermissionsExt;
    let (root, dirs) = dirs_in("model");
    let folder = root.join("llamacpp/models/openfern/fern");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["model.yml", "model.gguf", ".crumpet"] {
        std::fs::write(folder.join(name), "").unwrap();
    }
    let mut app = entry("hf:openfern/fern");
    app.store_managed = true;
    app.path = Some(folder.join("model.yml").display().to_string());
    let shelf = Shelf::of(vec![app]);
    let take = || files("hf:openfern/fern", &dirs, &|change| shelf.save(change));
    let locks = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    locks(0o555);
    // (Whoever may do everything is not stopped by it.)
    if std::fs::write(folder.join("probe"), "").is_err() {
        assert_eq!(take().unwrap_err().told("Fern").summary, "Fern could not be uninstalled.");
        assert!(shelf.ids().len() == 1 && folder.join("model.gguf").exists());
    }
    locks(0o755);
    assert_eq!(take().unwrap(), Gone::Uninstalled);
    assert!(shelf.ids().is_empty() && !folder.join("model.gguf").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// It was a Windows program before there was a version for this system: that Windows goes with
/// it, and where some of it stays, the app is not said to be gone.
#[cfg(unix)]
#[test]
fn the_windows_it_was_set_up_in_before_is_not_left_behind_unsaid() {
    use std::os::unix::fs::PermissionsExt;
    let (root, dirs) = dirs_in("windows");
    let id = "github:kestrel-sh/kestrel";
    let file = root.join("apps/Kestrel.AppImage");
    std::fs::write(&file, "").unwrap();
    let windows = crate::winrun::folder_for_app(&dirs, id, None);
    std::fs::create_dir_all(windows.join("prefix/world")).unwrap();
    std::fs::write(windows.join("run"), "").unwrap();
    std::fs::write(windows.join("prefix/world/save"), "").unwrap();
    let mut app = entry(id);
    app.store_managed = true;
    app.path = Some(file.display().to_string());
    let shelf = Shelf::of(vec![app]);
    let take = || files(id, &dirs, &|change| shelf.save(change));
    let locks = |mode| {
        std::fs::set_permissions(windows.join("prefix/world"), std::fs::Permissions::from_mode(mode)).unwrap();
    };
    locks(0o555);
    // (Whoever may do everything is not stopped by it.)
    if std::fs::write(windows.join("prefix/world/probe"), "").is_err() {
        assert_eq!(take().unwrap_err().told("Kestrel").summary, "Kestrel could not be uninstalled.");
        assert_eq!(shelf.ids(), [id]);
        assert!(!file.exists() && windows.exists());
    }
    locks(0o755);
    assert_eq!(take().unwrap(), Gone::Uninstalled);
    assert!(shelf.ids().is_empty() && !windows.exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// Only Teacake can take an Android app off: where it is gone, that is what the person reads.
#[cfg(target_os = "linux")]
#[test]
fn an_android_app_that_cannot_go_says_why() {
    let (root, mut dirs) = dirs_in("android");
    dirs.programs = vec![];
    // Its engine is here still, and the app in it.
    let engine = root.join("own/app/io.github.Jimbambuli.ApkStarter/x86_64/teacake/active");
    std::fs::create_dir_all(engine).unwrap();
    let program = crate::teacake::root(&dirs).join("org.example.kestrel/run");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, "").unwrap();
    let mut app = entry("fdroid:org.example.kestrel");
    app.store_managed = true;
    app.path = Some(program.display().to_string());
    let shelf = Shelf::of(vec![app]);
    let why = files("fdroid:org.example.kestrel", &dirs, &|change| shelf.save(change)).unwrap_err().to_string();
    assert!(why.contains("Teacake"), "{why}");
    assert_eq!(shelf.ids(), ["fdroid:org.example.kestrel"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn a_flatpak_stays_in_the_library_until_flatpak_has_taken_it_off() {
    let (root, dirs) = dirs_in("flatpak");
    let there = root.join("own/app/org.example.Kestrel");
    std::fs::create_dir_all(&there).unwrap();
    let id = "flathub:org.example.Kestrel";
    let shelf = Shelf::of(vec![entry(id)]);
    let take = || flatpak(id, ("org.example.Kestrel", None, false), &dirs, &[], &|change| shelf.save(change));
    let log = root.join("asked");
    let program = |goes: &str| {
        let says = format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in uninstall*Kestrel*) {goes};; esac\n",
            log.display()
        );
        crate::test_program::a_program(&dirs.flatpak, &says);
    };
    // The password was not given.
    program("exit 1");
    assert!(take().is_err());
    assert_eq!(shelf.ids(), [id]);
    // Nor for one from a file or a store the person added, which is the person's own copy.
    for (id, store, from_file) in
        [("github:kestrel-sh/kestrel", None, true), ("flatpak:shop/org.example.Kestrel", Some("shop"), false)]
    {
        let shelf = Shelf::of(vec![entry(id)]);
        let app = ("org.example.Kestrel", store, from_file);
        assert!(flatpak(id, app, &dirs, &[], &|change| shelf.save(change)).is_err(), "{id}");
        assert_eq!(shelf.ids(), [id]);
    }
    program(&format!("rm -r '{}'", there.display()));
    assert_eq!(take().unwrap(), Gone::Uninstalled);
    assert!(shelf.ids().is_empty());
    // (That one is not waited for.)
    let runtimes = "uninstall --unused --noninteractive --assumeyes";
    let asked = || std::fs::read_to_string(&log).unwrap();
    for _ in 0..200 {
        if asked().trim_end().ends_with(runtimes) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(asked().trim_end().ends_with(runtimes), "{}", asked());
    // Gone already, by another way: that is no failure.
    shelf.save(&mut |library| library.library.push(entry(id))).unwrap();
    program("exit 1");
    assert_eq!(take().unwrap(), Gone::Uninstalled);
    assert!(shelf.ids().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}
