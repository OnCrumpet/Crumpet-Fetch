//! Against the stand-in for Legendary, a made-up GOG and a keyring in memory.

use super::*;
use crate::legendary::tests as epics;
use crumpet_fetch_accounts::secrets::{Place, Vault};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;

const CODE: &str = "0123456789abcdef0123456789abcdef";

#[derive(Default)]
struct Memory(Mutex<BTreeMap<String, String>>);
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
    going: AtomicBool,
    steps: Mutex<Vec<Step>>,
    opened: Mutex<Vec<String>>,
}

impl App {
    fn new(dirs: Dirs, http: Arc<dyn Http>) -> App {
        App {
            dirs,
            http,
            window: None,
            browser: None,
            going: AtomicBool::new(true),
            steps: Mutex::default(),
            opened: Mutex::default(),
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
        Waits { starts_within: Duration::from_millis(300), ..Waits::default() }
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
    std::fs::create_dir_all(&session).unwrap();
    std::fs::write(session.join("cookies"), "Ada's").unwrap();
    let rest = sign_out(Shop::Epic, &app.dirs, &keeper, &windows, &save).unwrap();
    assert!(keeper.take(secrets::EPIC).is_none() && shelf.0.borrow().epic.is_none());
    assert!(!window::session_kept(&session), "not shown to the next person from now on");
    if !cfg!(target_os = "macos") {
        after_sign_out(rest, &app.dirs, &windows).unwrap();
        assert!(!session.exists());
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
    assert_eq!(signed_in(ask(Shop::Steam, Way::Browser, &app)).account.owned(), 2);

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
    let session = Shop::Epic.session(&dirs);
    let left = || {
        std::fs::create_dir_all(&session).unwrap();
        std::fs::write(session.join("cookies"), "half a sign-in").unwrap();
    };
    left();
    let file = dirs.config.join("library.json");
    let theirs = Library { epic: Some(EpicAccount::default()), ..Default::default() };
    theirs.save(&file).unwrap();
    came_to_nothing(Shop::Epic, &dirs, &file, &SignInWindow::new()).unwrap();
    assert!(session.exists(), "it is that sign-in's");
    Library::default().save(&file).unwrap();
    came_to_nothing(Shop::Epic, &dirs, &file, &SignInWindow::new()).unwrap();
    assert!(!session.exists());
}
