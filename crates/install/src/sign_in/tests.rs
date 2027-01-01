//! Against the stand-in for Legendary, a made-up GOG and a keyring in memory.

use super::*;
use crate::legendary::tests as epics;
use crumpet_fetch_accounts::secrets::{Place, Vault};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::Mutex;

const CODE: &str = "0123456789abcdef0123456789abcdef";

/// `true` for a keyring that is locked: it says what it has, and forgets nothing.
#[derive(Default)]
struct Memory(Mutex<BTreeMap<String, String>>, AtomicBool);
impl Vault for Memory {
    fn place(&self) -> Place {
        Place::Keyring
    }
    fn get(&self, name: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }
    fn set(&self, name: &str, value: &str) -> Result<()> {
        self.0.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }
    fn forget(&self, name: &str) -> Result<()> {
        if self.1.load(SeqCst) {
            return Err(Error::Unsupported("The keyring is locked.".into()));
        }
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

fn keeper() -> Keeper {
    Keeper::new(Arc::new(Memory::default()))
}

/// GOG, which gives a key for the one code it knows.
struct Gog;
impl Http for Gog {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn get_private(&self, url: &str) -> Result<String> {
        match url.contains("&code=agoodcode&") {
            true => Ok(r#"{"access_token":"now","refresh_token":"lasting","user_id":"7"}"#.into()),
            false => Err(Error::NotFound(url.to_string())),
        }
    }
    fn get_signed(&self, _: &str, _: &str) -> Result<String> {
        Ok(r#"{"owned":[3,1,2]}"#.into())
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        panic!("{url} is not fetched")
    }
}

/// An app: what its window hands back, and what Crumpet Browser writes.
struct App {
    dirs: Dirs,
    http: Arc<dyn Http>,
    window: Option<&'static str>,
    browser: Option<&'static str>,
    /// The person stops it once Crumpet Browser is open.
    stops: bool,
    going: AtomicBool,
    patience: Duration,
    steps: Mutex<Vec<Step>>,
    opened: Mutex<Vec<String>>,
    /// What another device sends, after an answer that somebody made up.
    phone: Option<&'static str>,
}

/// Another device, on the page of one store.
struct Phone(&'static str, Mutex<Vec<Sent>>);
impl OtherDevice for Phone {
    fn address(&self) -> String {
        format!("https://example.invalid/{}", self.0)
    }
    fn letters(&self) -> Option<String> {
        Some("ABCD".into())
    }
    fn take(&self) -> Option<Sent> {
        self.1.lock().unwrap().pop()
    }
}

impl App {
    fn new(dirs: Dirs, http: Arc<dyn Http>) -> App {
        App {
            dirs,
            http,
            window: None,
            browser: None,
            stops: false,
            going: AtomicBool::new(true),
            patience: Waits::default().answers_within,
            steps: Mutex::default(),
            opened: Mutex::default(),
            phone: None,
        }
    }
    fn opened(&self) -> Vec<String> {
        std::mem::take(&mut self.opened.lock().unwrap())
    }
    fn steps(&self) -> Vec<Step> {
        std::mem::take(&mut self.steps.lock().unwrap())
    }
}

impl Asks for App {
    fn app(&self) -> &str {
        "Crumpet Test"
    }
    fn http(&self) -> Arc<dyn Http> {
        self.http.clone()
    }
    fn dirs(&self) -> &Dirs {
        &self.dirs
    }
    fn going(&self) -> bool {
        self.going.load(SeqCst)
    }
    fn waits(&self) -> Waits {
        Waits { starts_within: Duration::from_millis(300), answers_within: self.patience }
    }
    fn step(&self, step: Step) {
        self.steps.lock().unwrap().push(step);
    }
    fn translated(&self, words: &str) -> String {
        words.to_string()
    }
    fn language(&self) -> String {
        "en".into()
    }
    fn window(&self, site: &str, folder: &Path) -> Result<Option<String>> {
        assert!(window::signing_in(folder).is_none(), "another app would clear this one's session");
        self.opened.lock().unwrap().push(format!("window {site}"));
        Ok(self.window.map(str::to_string))
    }
    fn other_device(&self, what: What, look: &str, done: &str) -> Option<Box<dyn OtherDevice>> {
        assert!(look.contains("Scan") && done.contains("Sent"));
        let name = match what {
            What::Gog => "gog",
            What::Epic => "epic",
        };
        let sent = vec![Sent::Answer(self.phone?.to_string()), Sent::MadeUp];
        Some(Box::new(Phone(name, sent.into())))
    }
    fn browser(&self) -> std::result::Result<TvBrowser, String> {
        Ok(TvBrowser { program: "crumpet-browser".into(), before: vec![] })
    }
    fn start(&self, _: &Path, args: &[String]) -> Result<()> {
        self.opened.lock().unwrap().push(format!("browser {}", args[0]));
        let to = args.iter().find_map(|arg| arg.strip_prefix("--hand-back-to=")).unwrap();
        assert!(!Path::new(to).exists(), "an earlier answer lies there");
        if let Some(said) = self.browser {
            std::fs::write(format!("{to}.asked"), "").unwrap();
            std::fs::write(to, said).unwrap();
        } else if self.stops {
            std::fs::write(format!("{to}.asked"), "").unwrap();
            self.going.store(false, SeqCst);
        }
        Ok(())
    }
}

/// The library in memory; `false` for one that cannot be written, which the app's own copy
/// has the change of all the same.
struct Shelf(RefCell<Library>, bool);
impl Shelf {
    fn save(&self, change: &mut dyn FnMut(&mut Library)) -> Result<()> {
        change(&mut self.0.borrow_mut());
        match self.1 {
            true => Ok(()),
            false => Err(Error::Unsupported("The disk is full.".into())),
        }
    }
}

/// What Legendary writes of an account's games.
fn a_note_of_legendarys(dirs: &Dirs) -> PathBuf {
    let note = legendary::home(dirs).join("data").join("assets.json");
    std::fs::create_dir_all(note.parent().unwrap()).unwrap();
    std::fs::write(&note, "{}").unwrap();
    note
}

fn signed_in(asked: Asked) -> SignedIn {
    asked.answer.unwrap().expect("somebody signed in")
}

#[test]
fn an_epic_account_is_kept_whole_and_nothing_of_it_stays_after_signing_out() {
    let Some(dirs) = epics::device("one-sign-in") else { return };
    let mut app = App::new(dirs, Arc::new(epics::NoNet));
    app.window = Some(CODE);
    let (keeper, shelf) = (keeper(), Shelf(Library::default().into(), true));
    let save = |change: &mut dyn FnMut(&mut Library)| shelf.save(change);

    let new = signed_in(ask(Shop::Epic, Way::Window, &app));
    assert_eq!((app.opened(), new.account.owned()), (vec!["window epic".to_string()], 1));
    assert!(keeper.take(secrets::EPIC).is_none() && shelf.0.borrow().epic.is_none(), "not before it is asked");
    assert_eq!(keep(new, &app.dirs, &keeper, &save).unwrap(), Kept::default());
    assert!(keeper.take(secrets::EPIC).is_some_and(|key| key.contains("refresh_token")));
    assert!(Shop::Epic.signed_in(&shelf.0.borrow()));

    let windows = SignInWindow::new();
    let session = Shop::Epic.session(&app.dirs);
    let noted = a_note_of_legendarys(&app.dirs);
    std::fs::create_dir_all(&session).unwrap();
    std::fs::write(session.join("cookies"), "Ada's").unwrap();
    let rest = sign_out(Shop::Epic, &app.dirs, &keeper, &windows, &save).unwrap();
    assert!(keeper.take(secrets::EPIC).is_none() && shelf.0.borrow().epic.is_none());
    assert!(!window::session_kept(&session), "not shown to the next person from now on");
    if !cfg!(target_os = "macos") {
        after_sign_out(rest, &app.dirs, &windows).unwrap();
        assert!(!session.exists() && !noted.exists());
    }
}

#[test]
fn on_a_tv_crumpet_browser_is_asked_and_the_window_only_where_it_cannot_answer() {
    let Some(dirs) = epics::device("one-browser") else { return };
    let mut app = App::new(dirs, Arc::new(Gog));
    let answers = |app: &App| {
        let left = std::fs::read_dir(app.dirs.cache.join("hand-back")).unwrap().count();
        assert_eq!(left, 0, "no code is left lying there");
    };
    app.browser = Some(r#"{"code":"agoodcode"}"#);
    let new = signed_in(ask(Shop::Gog, Way::Browser, &app));
    assert_eq!(new.account, Account::Gog(GogAccount { user: "7".into(), owned: vec![1, 2, 3] }));
    assert_eq!(new.key.as_deref(), Some("lasting"));
    assert_eq!(app.opened(), ["browser --hand-back=gog-sign-in"]);
    answers(&app);

    // The person said no.
    app.browser = Some(r#"{"declined":true}"#);
    assert_eq!(ask(Shop::Gog, Way::Browser, &app).answer.unwrap(), None);
    assert_eq!((app.opened().len(), app.steps()), (1, vec![]));
    answers(&app);

    // One from before it knew how never says that it was asked.
    (app.browser, app.window) = (None, Some(r#"{"code":"agoodcode"}"#));
    assert_eq!(signed_in(ask(Shop::Gog, Way::Browser, &app)).account.owned(), 3);
    assert_eq!(app.opened(), ["browser --hand-back=gog-sign-in", "window gog"]);
    assert_eq!(app.steps(), [Step::WindowInstead(Shop::Gog.older_browser().into())]);

    // Steam's answer is what is owned itself.
    app.browser = Some(r#"{"steamid":"76561198000000001","owned":[620,440]}"#);
    let new = signed_in(ask(Shop::Steam, Way::Browser, &app));
    assert_eq!((new.account.owned(), new.in_window), (2, false));
    app.window = app.browser;
    assert!(signed_in(ask(Shop::Steam, Way::Window, &app)).in_window, "the session there is this account's");

    // Stopped while Crumpet Browser is open: that is heard, and not waited out.
    (app.browser, app.window, app.stops, app.patience) = (None, None, true, Duration::from_secs(20));
    for shop in [Shop::Steam, Shop::Gog] {
        let began = Instant::now();
        assert_eq!(ask(shop, Way::Browser, &app).answer.unwrap(), None);
        assert!(began.elapsed() < Duration::from_secs(10), "{shop:?}");
        app.going.store(true, SeqCst);
    }
    app.stops = false;

    // Closed, it is no error; and stopped, no window opens after it.
    app.window = None;
    assert_eq!(ask(Shop::Gog, Way::Window, &app).answer.unwrap(), None);
    app.opened();
    app.going.store(false, SeqCst);
    for way in [Way::Browser, Way::Window] {
        assert_eq!(ask(Shop::Gog, way, &app).answer.unwrap(), None);
    }
    assert_eq!(app.opened(), Vec::<String>::new());
}

#[test]
fn from_another_device_only_what_was_sealed_for_this_one_is_an_answer() {
    let said = |answers: Vec<Sent>, patience: Duration| {
        let answers = RefCell::new(answers.into_iter());
        sent(&|| answers.borrow_mut().next(), &|| true, patience)
    };
    let real = || Sent::Answer("agoodcode".into());
    let short = Duration::from_millis(20);
    assert_eq!(said(vec![Sent::MadeUp, Sent::MadeUp, real()], short).unwrap().as_deref(), Some("agoodcode"));
    let made_up = said([vec![Sent::MadeUp; MADE_UP], vec![real()]].concat(), short).unwrap_err().to_string();
    assert!(made_up.contains("not sealed for this device"), "{made_up}");
    let nothing = said(vec![], short).unwrap_err().to_string();
    assert!(nothing.contains("Nothing came from your phone"), "{nothing}");
    assert_eq!(sent(&|| Some(real()), &|| false, short).unwrap(), None, "the person stopped it");
}

#[test]
fn an_account_that_could_not_be_kept_leaves_nobody_signed_in() {
    let Some(dirs) = epics::device("one-not-kept") else { return };
    let mut app = App::new(dirs, Arc::new(epics::NoNet));
    app.window = Some(CODE);
    let (keeper, shelf) = (keeper(), Shelf(Library::default().into(), false));
    let save = |change: &mut dyn FnMut(&mut Library)| shelf.save(change);
    let failed = keep(signed_in(ask(Shop::Epic, Way::Window, &app)), &app.dirs, &keeper, &save).unwrap_err();
    assert_eq!(failed.to_string(), "The disk is full.");
    assert!(keeper.take(secrets::EPIC).is_none() && shelf.0.borrow().epic.is_none());
}

#[test]
fn a_sign_out_that_could_not_be_written_down_did_not_happen() {
    let Some(dirs) = epics::device("one-sign-out") else { return };
    for shop in [Shop::Gog, Shop::Epic] {
        let (keeper, library) = (
            keeper(),
            Library {
                gog: Some(GogAccount { user: "7".into(), owned: vec![1] }),
                epic: Some(EpicAccount { name: "Ada".into(), ..Default::default() }),
                ..Default::default()
            },
        );
        let name = shop.key().unwrap();
        keeper.put(name, "the key").unwrap();
        let shelf = Shelf(library.clone().into(), false);
        let save = |change: &mut dyn FnMut(&mut Library)| shelf.save(change);
        assert!(sign_out(shop, &dirs, &keeper, &SignInWindow::new(), &save).is_err());
        assert_eq!(*shelf.0.borrow(), library, "{shop:?}");
        assert_eq!((keeper.take(name).as_deref(), keeper.owed().len()), (Some("the key"), 0), "{shop:?}");
    }
}

#[test]
fn steams_key_is_never_used_for_another_account_and_the_hours_are_the_new_ones() {
    let Some(dirs) = epics::device("one-steam") else { return };
    let (keeper, shelf) = (keeper(), Shelf(Library::default().into(), true));
    let save = |change: &mut dyn FnMut(&mut Library)| shelf.save(change);
    let account = |steamid: &str, played: &[(u32, u64, u64)]| {
        SignedIn::from(SteamAccount {
            steamid: steamid.into(),
            owned: vec![440],
            played: played.to_vec(),
            ..Default::default()
        })
    };
    let own = |made| {
        keeper.put(secrets::STEAM_KEY, "its key").unwrap();
        steam_key::keep(&dirs.config, "1", made).unwrap();
    };
    own(true);
    assert!(!keep(account("1", &[(440, 60, 0)]), &dirs, &keeper, &save).unwrap().key_stays);
    assert!(keeper.take(secrets::STEAM_KEY).is_some() && steams_hours(&dirs).exists(), "the same account's");
    assert!(keep(account("2", &[]), &dirs, &keeper, &save).unwrap().key_stays);
    assert!(keeper.take(secrets::STEAM_KEY).is_none() && !steams_hours(&dirs).exists());
    // The person's own, which they put there themselves, is only forgotten.
    own(false);
    assert!(!keep(account("2", &[]), &dirs, &keeper, &save).unwrap().key_stays);
    assert!(keeper.take(secrets::STEAM_KEY).is_none());

    // Not written down: whoever was signed in still is.
    let shelf = Shelf(shelf.0, false);
    let save = |change: &mut dyn FnMut(&mut Library)| shelf.save(change);
    keep(account("3", &[]), &dirs, &keeper, &save).unwrap_err();
    assert_eq!(shelf.0.borrow().steam.as_ref().unwrap().steamid, "2");

    // The key a Crumpet app made is taken away in the window, so its session waits for that.
    let session = Shop::Steam.session(&dirs);
    std::fs::create_dir_all(&session).unwrap();
    std::fs::write(session.join("cookies"), "Ada's").unwrap();
    steam_key::keep(&dirs.config, "2", true).unwrap();
    let shelf = Shelf(shelf.0, true);
    let save = |change: &mut dyn FnMut(&mut Library)| shelf.save(change);
    assert!(sign_out(Shop::Steam, &dirs, &keeper, &SignInWindow::new(), &save).unwrap().revoke);
    assert!(window::session_kept(&session) && shelf.0.borrow().steam.is_none());
    assert!(!sign_out(Shop::Steam, &dirs, &keeper, &SignInWindow::new(), &save).unwrap().revoke);
    assert!(!window::session_kept(&session));
}

/// Steam's key is owed a second try as the sign-ins are, whichever way the account goes; and a
/// sign-out that did not happen leaves it.
#[test]
fn steams_key_that_a_locked_keyring_keeps_is_forgotten_at_the_next_start() {
    let Some(dirs) = epics::device("one-locked") else { return };
    let account = |steamid: &str| SteamAccount { steamid: steamid.into(), owned: vec![440], ..Default::default() };
    let there = |locked: bool, writes: bool| {
        let memory = Arc::new(Memory::default());
        memory.set(secrets::STEAM_KEY, "its key").unwrap();
        memory.1.store(locked, SeqCst);
        steam_key::keep(&dirs.config, "1", false).unwrap();
        let library = Library { steam: Some(account("1")), ..Default::default() };
        (Keeper::new(memory), Shelf(library.into(), writes))
    };
    let owed = |shelf: &Shelf| shelf.0.borrow().sign_ins.signed_out.clone();

    let (keeper, shelf) = there(true, true);
    sign_out(Shop::Steam, &dirs, &keeper, &SignInWindow::new(), &|change| shelf.save(change)).unwrap();
    assert_eq!(owed(&shelf), [secrets::STEAM_KEY]);
    let (keeper, shelf) = there(true, true);
    keep(account("2").into(), &dirs, &keeper, &|change| shelf.save(change)).unwrap();
    assert_eq!(owed(&shelf), [secrets::STEAM_KEY]);
    // A keyring that does as it is told: nothing is owed.
    let (keeper, shelf) = there(false, true);
    sign_out(Shop::Steam, &dirs, &keeper, &SignInWindow::new(), &|change| shelf.save(change)).unwrap();
    assert!(owed(&shelf).is_empty() && keeper.take(secrets::STEAM_KEY).is_none());
    // Not written down: the account and its key are there still.
    let (keeper, shelf) = there(false, false);
    sign_out(Shop::Steam, &dirs, &keeper, &SignInWindow::new(), &|change| shelf.save(change)).unwrap_err();
    assert!(shelf.0.borrow().steam.is_some() && keeper.take(secrets::STEAM_KEY).is_some());
    assert!(steam_key::kept(&dirs.config).is_some());
}

#[test]
fn a_game_claimed_since_is_news_and_a_sign_out_meanwhile_is_not_undone() {
    let Some(dirs) = epics::device("one-again") else { return };
    let (keeper, shelf) = (keeper(), Shelf(Library::default().into(), true));
    let save = |change: &mut dyn FnMut(&mut Library)| shelf.save(change);
    keeper.put(secrets::EPIC, r#"{"refresh_token":"r1","account_id":"7","displayName":"Ada"}"#).unwrap();
    let again = || owned_again(Shop::Epic, &epics::NoNet, &dirs, &keeper, &mut || true).unwrap().unwrap();
    assert!(!keep_owned(again(), &save).unwrap() && shelf.0.borrow().epic.is_none(), "nobody is signed in");
    shelf.0.borrow_mut().epic = Some(EpicAccount { name: "Ada".into(), ..Default::default() });
    assert!(keep_owned(again(), &save).unwrap());
    assert!(!keep_owned(again(), &save).unwrap(), "the same as before");
    assert_eq!(shelf.0.borrow().epic.as_ref().unwrap().owned.len(), 1);
    keeper.forget(secrets::EPIC);
    let gone = owned_again(Shop::Epic, &epics::NoNet, &dirs, &keeper, &mut || true).unwrap_err();
    assert!(!sign_in_again(&gone), "whoever signed out is not asked to sign in");
}

#[test]
fn what_a_stopped_sign_in_left_goes_unless_another_app_signed_in() {
    let Some(dirs) = epics::device("one-nothing") else { return };
    if cfg!(target_os = "macos") {
        return;
    }
    let file = dirs.config.join("library.json");
    let left = |shop: Shop| {
        let session = shop.session(&dirs);
        window::begin(&session).unwrap();
        std::fs::create_dir_all(&session).unwrap();
        std::fs::write(session.join("cookies"), "half a sign-in").unwrap();
        session
    };
    let theirs = Library {
        steam: Some(SteamAccount::default()),
        gog: Some(GogAccount::default()),
        epic: Some(EpicAccount::default()),
        ..Default::default()
    };
    for shop in Shop::ALL {
        let session = left(shop);
        theirs.save(&file).unwrap();
        came_to_nothing(shop, &dirs, &file, &SignInWindow::new()).unwrap();
        assert!(session.exists(), "{shop:?}: it is that sign-in's");
        // (A folder cannot be read as the library. One that cannot be read does not say that
        // nobody is signed in.)
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let noted = a_note_of_legendarys(&dirs);
        came_to_nothing(shop, &dirs, &file, &SignInWindow::new()).unwrap();
        assert!(session.exists() && noted.exists(), "{shop:?}: nobody knows whose it is");
        std::fs::remove_dir(&file).unwrap();
        Library::default().save(&file).unwrap();
        came_to_nothing(shop, &dirs, &file, &SignInWindow::new()).unwrap();
        assert!(!session.exists() && !window::was_begun(&session), "{shop:?}");
        assert_eq!(noted.exists(), shop != Shop::Epic, "{shop:?}");
    }
}

/// A review is posted on the store's own page, with nobody signed in under Settings: the
/// person goes on using that session, whatever else happens.
#[test]
fn the_session_a_review_was_posted_with_is_no_sign_ins() {
    let Some(dirs) = epics::device("one-review") else { return };
    if cfg!(target_os = "macos") {
        return;
    }
    let file = dirs.config.join("library.json");
    Library::default().save(&file).unwrap();
    for shop in [Shop::Steam, Shop::Gog] {
        let session = shop.session(&dirs);
        std::fs::create_dir_all(&session).unwrap();
        std::fs::write(session.join("cookies"), "the reviewer's").unwrap();
        came_to_nothing(shop, &dirs, &file, &SignInWindow::new()).unwrap();
        assert!(session.join("cookies").exists(), "{shop:?}");
        // A sign-in opened over it, and closed.
        let app = App::new(dirs.clone(), Arc::new(Gog));
        assert_eq!(ask(shop, Way::Window, &app).answer.unwrap(), None);
        came_to_nothing(shop, &dirs, &file, &SignInWindow::new()).unwrap();
        assert!(session.join("cookies").exists(), "{shop:?}: it was there before");
    }
}

/// Signed out with no network: the session stays, for the key Steam made to be taken away with.
/// Whoever signs in next does not come in as the one before, and is not asked for their own.
#[test]
fn the_session_kept_for_steams_key_is_not_for_the_next_person() {
    let Some(dirs) = epics::device("one-next") else { return };
    if cfg!(target_os = "macos") {
        return;
    }
    let file = dirs.config.join("library.json");
    Library::default().save(&file).unwrap();
    steam_key::keep(&dirs.config, "1", true).unwrap();
    assert!(steam_key::forget(&dirs.config));
    let session = Shop::Steam.session(&dirs);
    std::fs::create_dir_all(&session).unwrap();
    std::fs::write(session.join("cookies"), "Ada's").unwrap();
    came_to_nothing(Shop::Steam, &dirs, &file, &SignInWindow::new()).unwrap();
    assert!(session.exists(), "the key goes first, as that account");
    let app = App::new(dirs.clone(), Arc::new(Gog));
    assert_eq!(ask(Shop::Steam, Way::Window, &app).answer.unwrap(), None);
    assert!(!window::session_kept(&session), "the window clears it before it opens");
    // Somebody else's, half signed in.
    SignInWindow::new().settle("steam", &session).unwrap();
    std::fs::create_dir_all(&session).unwrap();
    std::fs::write(session.join("cookies"), "Grace's").unwrap();
    assert_eq!(steam_key::owed(&dirs.config, None, true), steam_key::Owed::Tell);
    came_to_nothing(Shop::Steam, &dirs, &file, &SignInWindow::new()).unwrap();
    assert!(!session.exists());
}

/// With the Steam app or in Crumpet Browser the window is not opened, and may hold the session
/// of the one before: who signed in is not to post a review as them.
#[test]
fn the_windows_session_is_never_left_to_another_account() {
    let Some(dirs) = epics::device("one-others") else { return };
    let (keeper, session) = (keeper(), Shop::Steam.session(&dirs));
    let account = |steamid: &str| SteamAccount { steamid: steamid.into(), owned: vec![440], ..Default::default() };
    // `before` is signed in, the key of `owed` is to be taken away, and "2" signs in.
    let stays = |before: Option<&str>, owed: Option<&str>, in_window: bool| {
        let _ = std::fs::remove_dir_all(&session);
        let _ = std::fs::remove_file(session.with_file_name("steam-session-to-forget"));
        std::fs::create_dir_all(&session).unwrap();
        std::fs::write(session.join("cookies"), "somebody's").unwrap();
        steam_key::settled(&dirs.config);
        if let Some(owed) = owed {
            steam_key::keep(&dirs.config, owed, true).unwrap();
            assert!(steam_key::forget(&dirs.config));
        }
        let library = Library { steam: before.map(account), ..Default::default() };
        let shelf = Shelf(library.into(), true);
        let new = SignedIn { in_window, ..SignedIn::from(account("2")) };
        keep(new, &dirs, &keeper, &|change| shelf.save(change)).unwrap();
        assert!(!window::was_begun(&session));
        window::session_kept(&session)
    };
    assert!(!stays(None, Some("1"), false), "left for the key of the one before");
    let later = steam_key::owed(&dirs.config, None, true);
    assert_eq!(later, steam_key::Owed::Tell, "not asked for in the session of whoever comes after");
    assert!(!stays(Some("1"), None, false), "of the account before");
    window::begin(&session).unwrap();
    assert!(!stays(None, None, false), "of a sign-in in the window that was left half done");
    assert!(stays(Some("2"), None, false), "the same account's");
    assert!(stays(None, None, false), "a review was posted with it");
    assert!(stays(Some("1"), None, true), "the new account's own");
}

/// Crumpet Browser stays open after the person gave up here, and may answer then.
#[test]
fn an_answer_nobody_waited_for_goes_unless_another_sign_in_waits() {
    let Some(dirs) = epics::device("one-late") else { return };
    let file = dirs.config.join("library.json");
    Library::default().save(&file).unwrap();
    for shop in [Shop::Steam, Shop::Gog] {
        let answer = hand_backs(&dirs).join(format!("{}.json", shop.site()));
        std::fs::create_dir_all(hand_backs(&dirs)).unwrap();
        std::fs::write(&answer, "a code").unwrap();
        let turn = window::signing_in(&shop.session(&dirs)).unwrap();
        came_to_nothing(shop, &dirs, &file, &SignInWindow::new()).unwrap();
        assert!(answer.exists(), "{shop:?}: another app waits for it");
        drop(turn);
        came_to_nothing(shop, &dirs, &file, &SignInWindow::new()).unwrap();
        assert!(!answer.exists(), "{shop:?}");
    }
}

/// Steam, whose code changes once, is scanned, and is approved.
#[derive(Default)]
struct Steam(AtomicUsize);
impl Http for Steam {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn post_form(&self, url: &str, _: &str) -> Result<String> {
        if url.contains("BeginAuthSession") {
            return Ok(
                r#"{"response":{"client_id":"1","request_id":"r","challenge_url":"https://s.team/q/1/1"}}"#.into()
            );
        }
        Ok(match self.0.fetch_add(1, SeqCst) {
            0 => r#"{"response":{"had_remote_interaction":false,"new_client_id":"2","new_challenge_url":"https://s.team/q/1/2"}}"#,
            1 | 2 => r#"{"response":{"had_remote_interaction":true}}"#,
            _ => r#"{"response":{"access_token":"aaa.eyJzdWIiOiI3NjU2MTE5ODAwMDAwMDAwMSJ9.signature"}}"#,
        }
        .into())
    }
    fn get_private(&self, url: &str) -> Result<String> {
        match url.contains("GetOwnedGames") {
            true => Ok(r#"{"response":{"games":[{"appid":570}]}}"#.into()),
            false => Err(Error::NotFound(url.to_string())),
        }
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        panic!("{url} is not fetched")
    }
}

#[test]
fn with_the_steam_app_every_new_code_is_shown_and_stopping_is_heard() {
    let Some(dirs) = epics::device("one-steam-app") else { return };
    let app = App::new(dirs, Arc::new(Steam::default()));
    let new = signed_in(ask(Shop::Steam, Way::Elsewhere, &app));
    let Account::Steam(account) = &new.account else { panic!("{new:?}") };
    assert_eq!((account.steamid.as_str(), &account.owned[..]), ("76561198000000001", &[570][..]));
    let code = |address: &str| Step::Codes { address: address.into(), letters: phone::steams_code(address) };
    let steps = [code("https://s.team/q/1/1"), code("https://s.team/q/1/2"), Step::Scanned(true)];
    assert_eq!(app.steps(), steps, "each said once");
    app.going.store(false, SeqCst);
    assert_eq!(ask(Shop::Steam, Way::Elsewhere, &app).answer.unwrap(), None);
    assert_eq!(app.steps(), []);
}

#[test]
fn what_another_device_sends_signs_in_and_what_somebody_made_up_does_not() {
    let Some(dirs) = epics::device("one-phone-answers") else { return };
    let mut app = App::new(dirs, Arc::new(Gog));
    app.phone = Some("agoodcode");
    let new = signed_in(ask(Shop::Gog, Way::Elsewhere, &app));
    assert!(matches!(&new.account, Account::Gog(account) if account.owned.len() == 3), "{new:?}");
    let codes =
        |name: &str| Step::Codes { address: format!("https://example.invalid/{name}"), letters: Some("ABCD".into()) };
    assert_eq!(app.steps(), [codes("gog"), Step::Answered]);
    app.http = Arc::new(epics::NoNet);
    app.phone = Some(CODE);
    let new = signed_in(ask(Shop::Epic, Way::Elsewhere, &app));
    assert!(matches!(&new.account, Account::Epic(_)), "{new:?}");
    assert_eq!(app.steps(), [codes("epic"), Step::Answered]);
}

#[test]
fn where_no_other_device_can_answer_that_is_said_before_anything_is_waited_for() {
    let Some(dirs) = epics::device("one-phone") else { return };
    let mut app = App::new(dirs, Arc::new(Gog));
    app.patience = Duration::from_millis(20);
    for shop in [Shop::Gog, Shop::Epic] {
        let why = ask(shop, Way::Elsewhere, &app).answer.unwrap_err().to_string();
        assert!(why.contains("Nothing came from your phone"), "{why}");
        let steps = app.steps();
        assert_eq!(steps, [Step::NoOtherDevice]);
    }
    app.going.store(false, SeqCst);
    assert_eq!(ask(Shop::Gog, Way::Elsewhere, &app).answer.unwrap(), None);
}

#[test]
fn a_key_is_never_printed_and_epics_word_that_it_ended_is_known() {
    let new = SignedIn { account: Account::Gog(GogAccount::default()), key: Some("lasting".into()), in_window: false };
    assert!(!format!("{new:?}").contains("lasting"));
    assert!(sign_in_again(&said::sign_in_to_epic_again()));
}
