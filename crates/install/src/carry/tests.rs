//! Nothing real is installed: a stand-in for what does it says what it was given.

use super::*;
use crate::os::FakeHost;
use crumpet_fetch::catalog::UpdateStatus;
use crumpet_fetch::compat::{Level, Verdict};
use crumpet_fetch::model::{Asset, ResolvedRelease};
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

/// A file that is there to be fetched. (The list of run recipes is not.)
struct Gives(&'static [u8]);
impl Http for Gives {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn download(&self, _: &str, to: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        std::fs::create_dir_all(to.parent().unwrap())?;
        std::fs::write(to, self.0)?;
        assert!(progress(1, Some(2)) && progress(2, Some(2)));
        Ok(String::new())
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
    /// What the library has of the app.
    here: Option<InstalledApp>,
    instead: Instead,
    /// Packages that were looked up.
    looked_up: RefCell<Vec<String>>,
    http: Arc<dyn Http>,
    /// What a package is installed by, where its source is there.
    package: Option<InstallOption>,
    accepted: Vec<String>,
    /// GOG's new key could not be kept, for this reason.
    not_kept: Option<String>,
    /// Whether FUSE goes into the system's image, and how often it was asked to.
    layers: (bool, Cell<u32>),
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
            here: None,
            instead: Box::new(instead),
            looked_up: RefCell::default(),
            http: Arc::new(Nothing),
            package: None,
            accepted: Vec::new(),
            not_kept: None,
            layers: (true, Cell::new(0)),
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
        self.http.clone()
    }
    fn accepted(&self) -> Vec<String> {
        self.accepted.clone()
    }
    fn layer_fuse(&self, _: &Path) -> bool {
        self.layers.1.set(self.layers.1.get() + 1);
        self.layers.0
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
            elevate: self.root.join("elevate"),
            programs: vec![self.root.join("bin")],
            ..Dirs::for_current_user()
        }
    }
    fn open(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn installed(&self, _: &str) -> Option<InstalledApp> {
        self.here.clone()
    }
    fn details(&self, id: &AppId) -> Result<AppDetails> {
        self.looked_up.borrow_mut().push(id.to_string());
        let option = self.package.clone().ok_or_else(|| Error::NotFound(id.to_string()))?;
        Ok(AppDetails {
            marks: Vec::new(),
            summary: AppSummary::new(id.clone(), "fuse2"),
            release: Some(ResolvedRelease {
                version: "2.9".into(),
                published: String::new(),
                prerelease: false,
                notes: String::new(),
                options: vec![option],
                hidden: Vec::new(),
            }),
            unavailable_reason: None,
            versions: Vec::new(),
            history: Vec::new(),
        })
    }
    fn gog_key(&self) -> Result<Working> {
        match self.signed_in {
            true => Ok(Working {
                access: "for one install".into(),
                not_kept: self.not_kept.clone().map(Error::Unsupported),
            }),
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
        replacing: Vec::new(),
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

/// While it is under way, and until it is put away, no other Crumpet app begins with it.
#[test]
fn nobody_else_installs_it_meanwhile() {
    let place: Rc<RefCell<PathBuf>> = Rc::default();
    let sees = place.clone();
    let person = Person::new("held", move |_| {
        assert!(Turn::now(&sees.borrow()).is_none(), "another app would begin with it too");
        Some(Ok(Outcome::default()))
    });
    let wanted = wanted("github:kestrel-sh/kestrel", Action::PlaceAppImage);
    *place.borrow_mut() = place_in_line(&person.dirs(), &wanted.id());
    let carried = person.installs(&wanted).0;
    assert!(carried.result.is_ok() && Turn::now(&place.borrow()).is_none(), "it is in no library yet");
    drop(carried);
    assert!(Turn::now(&place.borrow()).is_some());
}

/// The install itself, not a stand-in for it: fetched, put in place, and told of.
#[test]
fn an_app_is_fetched_and_put_in_place() {
    let mut person = Person::new("real", |_| None);
    person.http = Arc::new(Gives(b"an app"));
    let wanted = wanted("github:kestrel-sh/kestrel", Action::PlaceAppImage);
    let (carried, told) = person.installs(&wanted);
    let file = carried.result.unwrap().file.unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"an app");
    assert!(file.starts_with(person.root.join("apps")) && !carried.restart);
    let percents: Vec<&News> = told.iter().filter(|news| matches!(news, News::Percent(_))).collect();
    assert_eq!(percents, [&News::Percent(50), &News::Percent(100)]);
    drop(carried.turn);
    // Another Crumpet app is at the same one: it is left to that.
    let theirs = Turn::now(&place_in_line(&person.dirs(), "GitHub:kestrel-sh/kestrel")).unwrap();
    let why = person.installs(&wanted).0.result.unwrap_err().told("Kestrel");
    assert_eq!(why.summary, "This is already being installed.");
    drop(theirs);
    assert!(person.installs(&wanted).0.result.is_ok());
}

/// (The package goes in through a stand-in for the system's question for the password.)
#[cfg(unix)]
#[test]
fn fuse_that_goes_in_leaves_the_app_as_it_is() {
    const NEEDS_IT: &[u8] = b"looks for libfuse.so.2";
    let installs = |tag: &str, file: &'static [u8], way: WithoutFuse, layers: bool| {
        let mut person = Person::new(tag, |_| None);
        person.http = Arc::new(Gives(file));
        person.layers.0 = layers;
        crate::test_program::a_program(&person.root.join("elevate"), "#!/bin/sh\necho \"$*\" > \"$0.asked\"\n");
        let mut package = wanted("pacman:fuse2", Action::RunCommand).option;
        package.plan.command = Some("sudo dnf install fuse2".into());
        person.package = Some(package);
        let wanted = Wanted { without_fuse: way, ..wanted("github:kestrel-sh/kestrel", Action::PlaceAppImage) };
        let carried = person.installs(&wanted).0;
        let message = carried.result.unwrap().message;
        // (The file is no real AppImage: that it was to be unpacked is said all the same.)
        let whole =
            message == format!("Installed to {}.", person.root.join("apps").display()) || !message.contains("npack");
        let asked = std::fs::read_to_string(person.root.join("elevate.asked")).unwrap_or_default();
        (whole, carried.restart, person.layers.1.get(), asked.trim().to_string())
    };
    let package = WithoutFuse::Install(AppId::parse("pacman:fuse2").unwrap());
    assert_eq!(installs("fuse-in", NEEDS_IT, package, true), (true, false, 0, "dnf install fuse2".into()));
    let layer = || WithoutFuse::Layer("rpm-ostree".into());
    assert_eq!(installs("fuse-layer", NEEDS_IT, layer(), true), (true, true, 1, String::new()));
    assert_eq!(installs("fuse-no-layer", NEEDS_IT, layer(), false), (false, false, 1, String::new()));
    assert_eq!(installs("fuse-not-needed", b"needs nothing", layer(), true), (true, false, 0, String::new()));
}

/// Once it is on a step with a name, that is told and no longer how much has come in; and
/// what comes with licences of its own goes in only where those were accepted.
#[cfg(unix)]
#[test]
fn a_windows_program_goes_in_with_the_licences_that_were_accepted() {
    let mut person = Person::new("windows", |_| None);
    person.http = Arc::new(Gives(b"MZ..some installer of no known kind.."));
    for folder in ["bin", "config/run-recipes"] {
        std::fs::create_dir_all(person.root.join(folder)).unwrap();
    }
    let puts_in = "#!/bin/sh\n[ \"$1\" = winetricks ] && exit 0\nmkdir -p \"$WINEPREFIX/drive_c/Program Files/Kestrel\"\nprintf app > \"$WINEPREFIX/drive_c/Program Files/Kestrel/Kestrel.exe\"\n";
    crate::test_program::a_program(&person.root.join("bin/umu-run"), puts_in);
    let recipe = r#"{"format":1,"id":"kestrel","name":"Kestrel","installers":["KestrelSetup.exe"],"winetricks":["corefonts"],"files":[{"path":"drive_c/kestrel.ini","content":"wide"}]}"#;
    let own = person.root.join("config/run-recipes/kestrel.json");
    std::fs::write(&own, recipe).unwrap();
    let mut wanted = wanted("github:kestrel-sh/kestrel", Action::WindowsApp);
    wanted.option.asset.name = "KestrelSetup.exe".into();
    wanted.option.asset.url = "https://example.invalid/KestrelSetup.exe".into();
    let owed = first::pieces_put_in(
        &Nothing,
        &person.dirs(),
        "arch",
        (&wanted.app.id, None),
        "KestrelSetup.exe",
        &wanted.option.asset.url,
    );
    assert_eq!(owed, ["corefonts"]);
    let why = person.installs(&wanted).0.result.unwrap_err().told("");
    assert_eq!(why.summary, "Open its page to install it: its licences are shown there first.");
    person.accepted = vec![crumpet_fetch::agreements::of_winetricks("corefonts").key];
    let (carried, told) = person.installs(&wanted);
    assert!(carried.result.unwrap().file.unwrap().is_file());
    drop(carried.turn);
    let begun = told.iter().position(|news| *news == News::Stage(Stage::GettingReady)).expect("said what it is on");
    assert!(told[..begun].contains(&News::Percent(100)));
    assert!(!told[begun..].iter().any(|news| matches!(news, News::Percent(_))), "{told:?}");
    // The recipe is the person's own: mended, it counts at the next install.
    let folder = crate::winrun::folder_for_app(&person.dirs(), &wanted.id(), None);
    let written = || std::fs::read_to_string(folder.join("prefix/drive_c/kestrel.ini")).unwrap();
    assert_eq!(written(), "wide");
    std::fs::write(&own, recipe.replace("wide", "narrow")).unwrap();
    person.installs(&wanted).0.result.unwrap();
    assert_eq!(written(), "narrow");
    // One that an earlier version gave a folder by another name is updated there, where what it
    // saved is, and gets no second Windows.
    let older = folder.with_file_name("kestrel");
    std::fs::rename(&folder, &older).unwrap();
    let mut here = InstalledApp::new(&wanted.app, "2.0", "", "", 1);
    here.store_managed = true;
    here.path = Some(older.join("run").display().to_string());
    person.here = Some(here);
    let file = person.installs(&wanted).0.result.unwrap().file.unwrap();
    assert!(file.starts_with(&older) && !folder.exists(), "{}", file.display());
    // What runs Windows programs is fetched on the way: how much of that is in is not said to
    // be the program's. (Here it is not what it should be, and nothing goes in.)
    std::fs::rename(person.root.join("bin/umu-run"), person.root.join("bin/python3")).unwrap();
    let (carried, told) = person.installs(&wanted);
    assert!(carried.result.is_err());
    let begun = told.iter().position(|news| *news == News::Stage(Stage::GettingReady)).expect("said what it is on");
    assert!(!told[begun..].iter().any(|news| matches!(news, News::Percent(_))), "{told:?}");
}

/// The installer of a GOG game is known by its name only once it is here, too late to ask
/// about the licences of what its run recipe puts in: it goes in without.
#[cfg(unix)]
#[test]
fn a_recipe_nobody_was_asked_about_does_not_stop_a_gog_game() {
    let person = Person::new("gog-recipe", |_| None);
    let bin = person.root.join("bin");
    for folder in [&bin, &person.root.join("config/run-recipes")] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let puts_in = r#"#!/bin/sh
echo "$*" >> "$0.asked"
mkdir -p "$WINEPREFIX/drive_c/Program Files/Kestrel"
printf app > "$WINEPREFIX/drive_c/Program Files/Kestrel/Kestrel.exe"
"#;
    crate::test_program::a_program(&bin.join("umu-run"), puts_in);
    let recipe =
        r#"{"format":1,"id":"kestrel","name":"Kestrel","installers":["setup_kestrel.exe"],"winetricks":["corefonts"]}"#;
    std::fs::write(person.root.join("config/run-recipes/kestrel.json"), recipe).unwrap();
    let installer = person.root.join("setup_kestrel.exe");
    std::fs::write(&installer, "MZ..some installer of no known kind..").unwrap();
    let set_up = |url: &str, accepted: &[String]| {
        crate::winrun::install(&Nothing, &person.dirs(), url, &installer, accepted, &mut |_, _| true)
    };
    let asked = || std::fs::read_to_string(bin.join("umu-run.asked")).unwrap_or_default();
    assert!(set_up("https://example.invalid/setup_kestrel.exe", &[]).is_err(), "that one has a page that asks");
    set_up("gog-game://7/windows", &[]).unwrap();
    assert!(!asked().contains("winetricks"), "{}", asked());
    set_up("gog-game://7/windows", &[crumpet_fetch::agreements::of_winetricks("corefonts").key]).unwrap();
    assert!(asked().contains("winetricks"), "accepted elsewhere, it is followed");
}

#[test]
fn a_gog_key_that_could_not_be_kept_is_told_and_the_install_goes_on() {
    let _one_at_a_time = LENDING.lock().unwrap_or_else(|e| e.into_inner());
    let mut person = Person::new("not-kept", |_| Some(Ok(Outcome::default())));
    person.not_kept = Some("the keyring is locked".into());
    let carried = person.installs(&wanted("gog:7", Action::GogGame)).0;
    assert!(carried.result.is_ok());
    assert!(carried.lines.iter().any(|line| line.contains("could not be kept (the keyring is locked)")));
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
    // It stands in the app menu. (An AppImage is offered on Linux alone; the entry is written
    // wherever it is put in place, as here on the other systems.)
    let in_menu = |person: &Person| std::fs::read_dir(person.root.join("menu")).is_ok_and(|menu| menu.count() > 0);
    assert!(in_menu(&person));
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
                marks: Vec::new(),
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
    let own = Agreement { key: "own".into(), ..licence.clone() };
    let lined = line_up(game.clone(), vec![own.clone()], &missing, &found).unwrap();
    let order: Vec<String> = lined.all.iter().map(Wanted::id).collect();
    assert_eq!(order, ["pacman:python", "github:kestrel-sh/launcher", "gog:7"]);
    assert_eq!(lined.owed, [own, licence.clone()], "each asked for once, its own too");
    // Still missing though it was put in line: the app is tried, and says so itself.
    let always = |_: &Wanted| Some(need("Python", "pacman:python"));
    assert_eq!(line_up(game.clone(), Vec::new(), &always, &found).unwrap().all.len(), 2);
    // Nothing is known to install for it.
    let nothing = |_: &Wanted| Some(First { name: "Python".into(), ..First::default() });
    assert_eq!(line_up(game.clone(), Vec::new(), &nothing, &found).unwrap().all.len(), 1);
    // Not to be found: nothing is begun.
    let nowhere = |_: &First| Err(Box::new(Told::new("Python isn't here.")));
    assert!(line_up(game, Vec::new(), &missing, &nowhere).is_err());
    // Its turn comes after another's that needed the same: what is there by now stays out.
    let left = |here: &[&str]| -> Vec<String> {
        let still = |wanted: &Wanted| missing(wanted).filter(|first| !here.contains(&first.name.as_str()));
        still_needed(lined.all.clone(), &still).iter().map(Wanted::id).collect()
    };
    assert_eq!(left(&[]), order);
    assert_eq!(left(&["Python"]), order[1..]);
    assert_eq!(left(&["Python", "Launcher"]), order[2..]);
}

/// Steam where there is no Flatpak: found all the same, and Flatpak goes in before it.
#[test]
fn what_comes_through_flatpak_has_flatpak_before_it() {
    let platform = |flatpak: bool| {
        let mut platform = crumpet_fetch::platform::Platform::preset("linux-x64-debian").unwrap();
        platform.linux.as_mut().unwrap().flatpak = flatpak;
        platform
    };
    let dirs = Dirs::for_current_user();
    let first = First {
        name: "Reel".into(),
        any: vec![AppId::parse("flathub:org.reelstudio.Reel").unwrap()],
        ..First::default()
    };
    for flatpak in [false, true] {
        let platform = platform(flatpak);
        let http = Arc::new(crumpet_fetch::demo::DemoHttp);
        let catalog = Catalog::new(platform.clone(), http, Default::default());
        let found = look_up(&first, &catalog, &[], &|_, _, _| Vec::new()).unwrap();
        assert_eq!(found.option.plan.action, Action::Flatpak);
        let needs = first::missing(&first.any[0], &found.option, &platform, &dirs, &[SourceKind::Apt], false);
        let any = needs.map(|needs| needs.any.iter().map(AppId::to_string).collect::<Vec<_>>());
        assert_eq!(any, (!flatpak).then(|| vec!["apt:flatpak".to_string()]));
    }
    // Nor is an age limit got round by there being no Flatpak yet.
    let http = Arc::new(crumpet_fetch::demo::DemoHttp);
    let mut catalog = Catalog::new(platform(false), http, Default::default());
    catalog.set_parental(crumpet_fetch::parental::Policy {
        family_mode: true,
        up_to_age: Some(3),
        ..Default::default()
    });
    assert!(look_up(&first, &catalog, &[], &|_, _, _| Vec::new()).is_err());
    // The person switched Flathub off: it is not brought in by another door.
    let http = Arc::new(crumpet_fetch::demo::DemoHttp);
    let mut catalog = Catalog::new(platform(false), http, Default::default());
    catalog.disabled = vec![SourceKind::Flathub];
    assert!(look_up(&first, &catalog, &[], &|_, _, _| Vec::new()).is_err());
    // The same for Python, before a Windows program; each is waited for once.
    let without = platform(false);
    let once = |helper, platform: &Platform| once_in(&told::Action::Install(helper), platform, false);
    let with_python = once(Helper::Python, &without).unwrap();
    assert!(with_python.runs_windows() && !without.runs_windows());
    assert_eq!(once(Helper::Python, &with_python), None);
    assert_eq!(once(Helper::Steam, &without), None);
    let brings = |id: &str| needs::brings_a_source(&AppId::parse(id).unwrap());
    for own in ["pacman", "aur", "apt", "dnf", "zypper", "apk"] {
        let [flatpak, snapd] = ["flatpak", "snapd"].map(|name| brings(&format!("{own}:{name}")));
        assert_eq!((flatpak, snapd), (Some(Helper::Flatpak), Some(Helper::Snapd)), "{own}");
    }
    assert_eq!((brings("apt:steam"), brings("github:flatpak/flatpak")), (None, None));
}
