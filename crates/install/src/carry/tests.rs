//! Nothing real is installed: a stand-in for what does it says what it was given.

use super::*;
use crate::os::FakeHost;
use crumpet_fetch::catalog::UpdateStatus;
use crumpet_fetch::compat::{Level, Verdict};
use crumpet_fetch::model::Asset;
use crumpet_fetch_accounts::gog_account::lent;
use std::cell::RefCell;
use std::sync::Mutex;

/// The sign-ins that are lent are one for the whole program: one test at a time.
pub(crate) static LENDING: Mutex<()> = Mutex::new(());

struct Nothing;
impl Http for Nothing {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
}

type Instead = Box<dyn Fn(&mut Progress) -> Option<Result<Outcome>>>;

/// A sign-in to Epic, as it is kept.
struct Session;
impl epic_account::Kept for Session {
    fn session(&self) -> Result<Option<String>> {
        Ok(None)
    }
    fn sign_outs(&self) -> u32 {
        0
    }
    fn keep(&self, _: &str, _: u32) -> Result<()> {
        Ok(())
    }
}

struct Person {
    root: PathBuf,
    host: FakeHost,
    signed_in: bool,
    going: Cell<bool>,
    instead: Instead,
    /// Packages that were looked up.
    looked_up: RefCell<Vec<String>>,
}

impl Person {
    fn new(tag: &str, instead: impl Fn(&mut Progress) -> Option<Result<Outcome>> + 'static) -> Person {
        let root = std::env::temp_dir().join(format!("crumpet-carry-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("apps")).unwrap();
        Person {
            root,
            host: FakeHost::default(),
            signed_in: true,
            going: Cell::new(true),
            instead: Box::new(instead),
            looked_up: RefCell::default(),
        }
    }

    /// Install it, and what was told on the way.
    fn installs(&self, wanted: &Wanted) -> (Carried, Vec<News>) {
        let told: Rc<RefCell<Vec<News>>> = Rc::default();
        let hears = told.clone();
        let carried = carry_out(wanted, self, Rc::new(move |news| hears.borrow_mut().push(news)));
        let told = told.borrow().clone();
        (carried, told)
    }
}

impl Drop for Person {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Carrier for Person {
    fn http(&self) -> Arc<dyn Http> {
        Arc::new(Nothing)
    }
    fn host(&self) -> &dyn crate::os::Host {
        &self.host
    }
    fn dirs(&self) -> Dirs {
        Dirs {
            applications: self.root.join("apps"),
            cache: self.root.join("cache"),
            menu: self.root.join("menu"),
            downloads: self.root.join("downloads"),
            config: self.root.join("config"),
            ..Dirs::for_current_user()
        }
    }
    fn open(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn installed(&self, _: &str) -> Option<InstalledApp> {
        None
    }
    fn details(&self, id: &AppId) -> Result<AppDetails> {
        self.looked_up.borrow_mut().push(id.to_string());
        Err(Error::NotFound(id.to_string()))
    }
    fn gog_key(&self) -> Result<Working> {
        match self.signed_in {
            true => Ok(Working { access: "for one install".into(), not_kept: None }),
            false => Err(crate::said::sign_in_to_gog()),
        }
    }
    fn epic_account(&self) -> Result<Arc<dyn epic_account::Kept>> {
        match self.signed_in {
            true => Ok(Arc::new(Session)),
            false => Err(crate::said::sign_in_to_epic()),
        }
    }
    fn store_key(&self, address: &str) -> Result<store_account::Loan> {
        let vault = crumpet_fetch_accounts::secrets::FileVault::new(self.root.join("sign-ins.json"));
        store_account::lend_for(&Nothing, &crumpet_fetch_accounts::secrets::Keeper::new(Arc::new(vault)), &[], address)
    }
    fn going(&self) -> bool {
        self.going.get()
    }
    fn instead(&self, _: &Wanted, progress: &mut Progress) -> Option<Result<Outcome>> {
        (self.instead)(progress)
    }
}

fn wanted(id: &str, action: Action) -> Wanted {
    let id = AppId::parse(id).unwrap();
    let asset = Asset {
        name: "Kestrel-2.1.0-x86_64.AppImage".into(),
        size: 4,
        url: "https://example.invalid/kestrel".into(),
        digest: None,
        info: None,
        adds_source: None,
        classic: false,
    };
    let info = crumpet_fetch::asset::classify(&asset.name).unwrap();
    let plan = crumpet_fetch::plan::InstallPlan { action, ..install::save_only() };
    Wanted {
        app: AppSummary::new(id, "kestrel"),
        option: InstallOption { asset, info, verdict: Verdict { level: Level::Native, note: None, score: 1 }, plan },
        version: "2.1.0".into(),
        name: "Kestrel".into(),
        offered: None,
        accepted: Vec::new(),
        without_fuse: WithoutFuse::Fine,
        seen: None,
    }
}

fn placed(file: &Path) -> Outcome {
    Outcome {
        message: format!("Installed to {}.", file.display()),
        file: Some(file.to_path_buf()),
        store_managed: true,
        ..Outcome::default()
    }
}

#[test]
fn a_sign_in_is_lent_for_the_install_alone() {
    let _one_at_a_time = LENDING.lock().unwrap_or_else(|e| e.into_inner());
    gog_account::take_back();
    for fails in [false, true] {
        let person = Person::new("lent", move |_| {
            assert_eq!(lent().as_deref(), Some("for one install"));
            Some(if fails { Err(Error::Cancelled) } else { Ok(Outcome::default()) })
        });
        let (carried, _) = person.installs(&wanted("gog:7", Action::GogGame));
        assert_eq!(carried.result.is_err(), fails);
        assert_eq!(lent(), None, "taken back, however it ended");
    }
    // Epic's the same way.
    epic_account::take_back();
    for fails in [false, true] {
        let person = Person::new("lent-epic", move |_| {
            assert!(epic_account::lent().is_some());
            Some(if fails { Err(Error::Cancelled) } else { Ok(Outcome::default()) })
        });
        let (carried, _) = person.installs(&wanted("epic:7", Action::EpicGame));
        assert_eq!(carried.result.is_err(), fails);
        assert!(epic_account::lent().is_none(), "taken back, however it ended");
    }
    // An app that is not from GOG has nothing to do with the sign-in there.
    let person = Person::new("not-lent", |_| {
        assert_eq!(lent(), None);
        Some(Ok(Outcome::default()))
    });
    assert!(person.installs(&wanted("github:kestrel-sh/kestrel", Action::PlaceAppImage)).0.result.is_ok());
    // Signed out: nothing is begun.
    let mut person = Person::new("signed-out", |_| panic!("begun with no sign-in"));
    person.signed_in = false;
    let why = person.installs(&wanted("gog:7", Action::GogGame)).0.result.unwrap_err().to_string();
    assert!(why.contains("Sign in to GOG"), "{why}");
    let why = person.installs(&wanted("epic:7", Action::EpicGame)).0.result.unwrap_err().to_string();
    assert!(why.contains("Sign in to Epic"), "{why}");
}

#[test]
fn how_far_it_is_is_told_once_for_each_percent_and_cancel_is_heard() {
    let person = Person::new("percent", |progress| {
        for (done, total) in
            [(0, None), (0, Some(0)), (1, Some(1000)), (9, Some(1000)), (500, Some(1000)), (2000, Some(1000))]
        {
            assert!(progress(done, total));
        }
        journal::note("Checked");
        Some(Ok(Outcome::default()))
    });
    let (carried, told) = person.installs(&wanted("github:kestrel-sh/kestrel", Action::PlaceAppImage));
    assert_eq!(told, [News::Percent(0), News::Percent(50), News::Percent(100), News::Line("Checked".into())]);
    assert_eq!(carried.lines, ["Checked"]);
    let person = Person::new("cancel", |progress| {
        Some(if progress(1, Some(2)) { Ok(Outcome::default()) } else { Err(Error::Cancelled) })
    });
    person.going.set(false);
    let (carried, _) = person.installs(&wanted("github:kestrel-sh/kestrel", Action::PlaceAppImage));
    assert!(matches!(carried.result, Err(Error::Cancelled)));
}

#[cfg(unix)]
#[test]
fn without_fuse_an_appimage_is_unpacked_where_its_package_does_not_come() {
    let ways = [WithoutFuse::Unpack, WithoutFuse::Install(AppId::parse("pacman:fuse2").unwrap()), WithoutFuse::Fine];
    for way in ways {
        let mut person = Person::new("fuse", |_| None);
        let file = person.root.join("apps/Kestrel.AppImage");
        crate::test_program::a_program(
            &file,
            "#!/bin/sh\nmkdir squashfs-root && echo '#!/bin/sh' > squashfs-root/AppRun\n",
        );
        let done = placed(&file);
        person.instead = Box::new(move |_| Some(Ok(done.clone())));
        let wanted = Wanted { without_fuse: way.clone(), ..wanted("github:kestrel-sh/kestrel", Action::PlaceAppImage) };
        let outcome = person.installs(&wanted).0.result.unwrap();
        let unpacked = person.root.join("apps/Kestrel.AppDir/AppRun");
        match way {
            WithoutFuse::Fine => assert_eq!(outcome.file, Some(file)),
            _ => {
                assert_eq!(outcome.file, Some(unpacked));
                assert!(outcome.message.ends_with("Unpacked, so it runs here without FUSE."), "{}", outcome.message);
            }
        }
        let asked = person.looked_up.borrow().clone();
        assert_eq!(asked.is_empty(), !matches!(way, WithoutFuse::Install(_)), "{asked:?}");
    }
}

/// The library, changed as a client does it.
struct Shelf(RefCell<Library>, bool);
impl Shelf {
    fn put(&self, person: &Person, wanted: &Wanted, outcome: &Outcome) -> Result<Put> {
        let library = self.0.borrow().clone();
        put_away(wanted, outcome, &person.dirs(), &library, 1_800_000_000, &|change| match self.1 {
            true => {
                change(&mut self.0.borrow_mut());
                Ok(())
            }
            false => Err(Error::Unsupported("The disk is full.".into())),
        })
    }
}

#[test]
fn what_went_through_is_in_the_library_and_the_version_before_it_goes() {
    let person = Person::new("put", |_| None);
    let (old, new) = (person.root.join("apps/Kestrel-2.0.0.AppImage"), person.root.join("apps/Kestrel-2.1.0.AppImage"));
    std::fs::write(&old, "old").unwrap();
    std::fs::write(&new, "new").unwrap();
    let wanted = Wanted {
        offered: Some(("2.2.0".into(), "AppImage".into())),
        ..wanted("github:kestrel-sh/kestrel", Action::PlaceAppImage)
    };
    let mut before = InstalledApp::new(&wanted.app, "2.0.0", "AppImage", "Kestrel-2.0.0.AppImage", 1);
    before.store_managed = true;
    before.path = Some(old.display().to_string());
    let library = Library { library: vec![before], ..Library::default() };
    // Not written down: nothing is taken away for it.
    let shelf = Shelf(library.clone().into(), false);
    assert!(shelf.put(&person, &wanted, &placed(&new)).is_err());
    assert!(old.exists() && new.exists());
    let shelf = Shelf(library.into(), true);
    let Put::InTheLibrary(put) = shelf.put(&person, &wanted, &placed(&new)).unwrap() else { panic!("not kept") };
    assert!(!old.exists() && new.exists());
    let library = shelf.0.borrow();
    let entry = library.installed("github:kestrel-sh/kestrel").unwrap();
    assert_eq!((entry.name.as_str(), entry.version.as_str()), ("Kestrel", "2.1.0"));
    assert_eq!(library.library.len(), 1);
    assert_eq!(put.before.unwrap().version, "2.0.0");
    // An older one than the store offers was chosen on purpose.
    assert_eq!(put.update, UpdateStatus::Available { version: "2.2.0".into(), label: "AppImage".into() });
    assert!(!put.own_copy_stays);
}

#[test]
fn what_is_handed_on_is_not_in_the_library() {
    let person = Person::new("on", |_| None);
    let shelf = Shelf(Library::default().into(), true);
    let done = Outcome::default();
    assert!(matches!(shelf.put(&person, &wanted("steam:10", Action::OpenStore), &done), Ok(Put::HandedOn)));
    assert!(matches!(shelf.put(&person, &wanted("pacman:vlc", Action::RunCommand), &done), Ok(Put::WithTheSystem)));
    assert!(shelf.0.borrow().library.is_empty());
}

#[test]
fn a_copy_the_person_keeps_is_the_one_that_is_updated() {
    let person = Person::new("own", |_| None);
    let (own, new) = (person.root.join("Kestrel.AppImage"), person.root.join("apps/Kestrel-2.1.0.AppImage"));
    std::fs::write(&own, "old").unwrap();
    std::fs::write(&new, "new").unwrap();
    let wanted = wanted("github:kestrel-sh/kestrel", Action::PlaceAppImage);
    let mut before = InstalledApp::new(&wanted.app, "2.0.0", "AppImage", "Kestrel.AppImage", 1);
    before.found_at = own.display().to_string();
    let shelf = Shelf(Library { library: vec![before], ..Library::default() }.into(), true);
    let Put::InTheLibrary(put) = shelf.put(&person, &wanted, &placed(&new)).unwrap() else { panic!("not kept") };
    assert_eq!(std::fs::read_to_string(&own).unwrap(), "new");
    assert!(!new.exists() && !put.own_copy_stays);
    assert_eq!(put.entry.path, Some(own.display().to_string()));
    // Where it cannot be replaced (here: its folder is gone), that is told.
    let entry = InstalledApp { found_at: person.root.join("gone/Kestrel.AppImage").display().to_string(), ..put.entry };
    std::fs::write(&new, "newer").unwrap();
    let shelf = Shelf(Library { library: vec![entry], ..Library::default() }.into(), true);
    let Put::InTheLibrary(put) = shelf.put(&person, &wanted, &placed(&new)).unwrap() else { panic!("not kept") };
    assert!(put.own_copy_stays && new.exists());
    assert_eq!(put.entry.path, Some(new.display().to_string()));
}

#[test]
fn extra_content_of_a_gog_game_leaves_with_the_game() {
    let person = Person::new("extra", |_| None);
    let mut wanted = wanted("gog:9", Action::GogGame);
    wanted.option.asset.url = crumpet_fetch::gog_titles::name_of_add_on(9, "linux", 8);
    let shelf = Shelf(Library::default().into(), true);
    let outcome = Outcome { message: "Added to the game.".into(), ..Outcome::default() };
    let Put::InTheLibrary(put) = shelf.put(&person, &wanted, &outcome).unwrap() else { panic!("not kept") };
    assert_eq!(put.entry.inside, "gog:8");
    assert_eq!(shelf.0.borrow().library[0].inside, "gog:8");
}

/// A game waits for a launcher, which waits for Python, and Python for nothing.
#[test]
fn what_an_app_needs_is_lined_up_before_it() {
    let game = wanted("gog:7", Action::GogGame);
    let chain = |of: &str| match of {
        "gog:7" => Some(("Launcher", "github:kestrel-sh/launcher")),
        "github:kestrel-sh/launcher" => Some(("Python", "pacman:python")),
        _ => None,
    };
    let need =
        |name: &str, id: &str| First { name: name.into(), any: vec![AppId::parse(id).unwrap()], ..First::default() };
    let missing = |wanted: &Wanted| chain(&wanted.id()).map(|(name, id)| need(name, id));
    let licence = Agreement { key: "licence".into(), name: "A licence".into(), url: String::new() };
    let found = |first: &First| {
        let one = self::wanted(&first.any[0].to_string(), Action::RunCommand);
        Ok(first::Found {
            details: AppDetails {
                summary: one.app,
                release: None,
                unavailable_reason: None,
                versions: Vec::new(),
                history: Vec::new(),
            },
            option: one.option,
            version: "3".into(),
            name: first.name.clone(),
            owed: vec![licence.clone()],
        })
    };
    let lined = line_up(game.clone(), &missing, &found).unwrap();
    let order: Vec<String> = lined.all.iter().map(Wanted::id).collect();
    assert_eq!(order, ["pacman:python", "github:kestrel-sh/launcher", "gog:7"]);
    assert_eq!(lined.owed, std::slice::from_ref(&licence), "asked for once");
    // Still missing though it was put in line: the app is tried, and says so itself.
    let always = |_: &Wanted| Some(need("Python", "pacman:python"));
    assert_eq!(line_up(game.clone(), &always, &found).unwrap().all.len(), 2);
    // Nothing is known to install for it.
    let nothing = |_: &Wanted| Some(First { name: "Python".into(), ..First::default() });
    assert_eq!(line_up(game.clone(), &nothing, &found).unwrap().all.len(), 1);
    // Not to be found: nothing is begun.
    let nowhere = |_: &First| Err(Box::new(Told::new("Python isn't here.")));
    assert!(line_up(game, &missing, &nowhere).is_err());
}
