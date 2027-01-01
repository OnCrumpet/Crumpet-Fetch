//! Signing in to Steam, GOG and Epic, the same way in every Crumpet app: from the
//! button that was pressed to what the person owns there, and out again.
//!
//! An app says which store and which [`Way`], shows the [`Step`]s as they come, and hands
//! what was signed in to [`keep`]. It has the buttons and the pages; which program shows a
//! store's page, what is waited for and for how long, where a key goes and what is cleared
//! afterwards is all here, so that it is the same wherever the person signs in.
//!
//! The person's password is never seen: it is typed into the store's own page, in a window
//! of its own ([`crumpet_fetch_accounts::window`]), in Crumpet Browser, or in the browser of
//! another device ([`crumpet_fetch_accounts::phone`]).
//!
//! Everything that asks somebody waits: [`ask`], [`owned_again`], [`after_sign_out`] and
//! [`came_to_nothing`] are to be called off the interface's thread.

use crate::install::{self, Dirs, TvBrowser};
use crate::{legendary, said};
use crumpet_fetch::account::{EpicAccount, GogAccount, SteamAccount};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::library::{Library, Opened};
use crumpet_fetch::model::SourceKind;
use crumpet_fetch::turn::Turn;
use crumpet_fetch_accounts::gog_account::HandedBack;
use crumpet_fetch_accounts::phone::{self, FromPhone, Sent, What};
use crumpet_fetch_accounts::secrets::{self, Keeper};
use crumpet_fetch_accounts::steam_qr::{self, Poll};
use crumpet_fetch_accounts::window::{self, SignInWindow};
use crumpet_fetch_accounts::{epic_account, gog_account, my_games, steam_account, steam_key, steam_played};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A store the person can have an account at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shop {
    Steam,
    Gog,
    Epic,
}

impl Shop {
    pub const ALL: [Shop; 3] = [Shop::Steam, Shop::Gog, Shop::Epic];

    /// The one whose games are of this source; `None` for one nobody signs in to here.
    pub fn of(kind: SourceKind) -> Option<Shop> {
        Shop::ALL.into_iter().find(|shop| shop.kind() == kind)
    }

    pub fn kind(self) -> SourceKind {
        match self {
            Shop::Steam => SourceKind::Steam,
            Shop::Gog => SourceKind::Gog,
            Shop::Epic => SourceKind::Epic,
        }
    }

    /// Its name for the sign-in window, and in the names of files.
    pub fn site(self) -> &'static str {
        match self {
            Shop::Steam => "steam", // (not shown)
            Shop::Gog => "gog",     // (not shown)
            Shop::Epic => "epic",   // (not shown)
        }
    }

    /// The folder in which the sign-in window keeps this store's session.
    pub fn session(self, dirs: &Dirs) -> PathBuf {
        dirs.config.join(format!("{}-session", self.site())) // (not shown)
    }

    /// What its key is called where sign-ins are kept. (Steam gives none: what the person
    /// owns there is read once, as they sign in.)
    fn key(self) -> Option<&'static str> {
        match self {
            Shop::Steam => None,
            Shop::Gog => Some(secrets::GOG),
            Shop::Epic => Some(secrets::EPIC),
        }
    }

    /// Is somebody signed in to it?
    pub fn signed_in(self, library: &Library) -> bool {
        match self {
            Shop::Steam => library.steam.is_some(),
            Shop::Gog => library.gog.is_some(),
            Shop::Epic => library.epic.is_some(),
        }
    }

    fn sign_out_of(self, library: &mut Library) {
        match self {
            Shop::Steam => library.steam = None,
            Shop::Gog => library.gog = None,
            Shop::Epic => library.epic = None,
        }
    }

    fn account(self, library: &Library) -> Option<Account> {
        match self {
            Shop::Steam => library.steam.clone().map(Account::Steam),
            Shop::Gog => library.gog.clone().map(Account::Gog),
            Shop::Epic => library.epic.clone().map(Account::Epic),
        }
    }

    /// What the person is told where signing in failed.
    pub fn could_not(self, why: &Error) -> String {
        match self {
            Shop::Steam => format!("Could not sign in to Steam: {why}"),
            Shop::Gog => format!("Could not sign in to GOG: {why}"),
            Shop::Epic => format!("Could not sign in to Epic: {why}"),
        }
    }

    /// What they are told once they have signed out.
    pub fn signed_out_said(self) -> &'static str {
        match self {
            Shop::Steam => "Signed out of Steam on this device",
            Shop::Gog => "Signed out of GOG on this device",
            Shop::Epic => "Signed out of Epic on this device",
        }
    }

    /// Why the window opens where Crumpet Browser is too old to have been asked.
    fn older_browser(self) -> &'static str {
        match self {
            Shop::Steam => "The Crumpet Browser on this device is from before it could sign you in to Steam. Update Crumpet Browser to sign in with the remote. The sign-in window is opening instead.",
            Shop::Gog => "The Crumpet Browser on this device is from before it could sign you in to GOG. Update Crumpet Browser to sign in with the remote. The sign-in window is opening instead.",
            Shop::Epic => "The Crumpet Browser on this device is from before it could sign you in to Epic. Update Crumpet Browser to sign in with the remote. The sign-in window is opening instead.",
        }
    }
}

/// How the person signs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// On the store's own page, in a small window beside the app.
    Window,
    /// On a TV: the same page in Crumpet Browser, which a remote can drive. Where that cannot
    /// be, in the window after all.
    Browser,
    /// On any other device, by scanning a code or by typing an address and some letters.
    Elsewhere,
}

/// What there is to show while a sign-in goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The codes that lead another device here: `address` to draw as a square code, and
    /// `letters` to type into the page at [`crumpet_fetch_accounts::sealed::PAGE`], where
    /// there are such. Steam's change now and then, and are said again.
    Codes { address: String, letters: Option<String> },
    /// No other device could reach this one: only signing in on this one is left.
    NoOtherDevice,
    /// Steam's code was scanned, and waits to be approved in the Steam app.
    Scanned(bool),
    /// The other device has answered; what follows takes a moment.
    Answered,
    /// Why the window opens, where something else was asked for. In English, to translate.
    WindowInstead(String),
}

/// What an app lends to a sign-in.
pub trait Asks: Sync {
    /// The app's name, as Steam shows it to the person who approves the sign-in.
    fn app(&self) -> &str;
    fn http(&self) -> Arc<dyn Http>;
    fn dirs(&self) -> &Dirs;
    /// Is this sign-in still waited for? `false` once the person has stopped it, or has begun
    /// another.
    fn going(&self) -> bool;
    fn step(&self, step: Step);
    /// Words of this module in the person's language, and which language that is: the page
    /// another device opens is in it.
    fn translated(&self, words: &str) -> String;
    fn language(&self) -> String;
    /// Show a store's page in the sign-in window ([`SignInWindow::ask`]).
    fn window(&self, site: &str, folder: &Path) -> Result<Option<String>>;
    /// Crumpet Browser, fetched first where the app can. Where it cannot be had, why the
    /// window opens instead ([`no_browser`], [`browser_needs_pin`], [`browser_failed`]).
    fn browser(&self) -> std::result::Result<TvBrowser, String> {
        install::find_tv_browser(self.dirs()).ok_or_else(no_browser)
    }
    fn start(&self, program: &Path, args: &[String]) -> Result<()> {
        install::launch_with(program, args)
    }
    /// The page of Crumpet's that another device opens, where it could reach this one. For
    /// an app's own tests, where there is no other device.
    fn other_device(&self, what: What, look: &str, done: &str) -> Option<Box<dyn OtherDevice>> {
        let waiting = FromPhone::start(what, &self.language(), look, done).ok()?;
        Some(Box::new(waiting))
    }
    /// How long is waited for whom. For an app's own tests, where nobody answers.
    fn waits(&self) -> Waits {
        Waits::default()
    }
}

/// What waits for another device's answer.
pub trait OtherDevice {
    fn address(&self) -> String;
    /// The letters to type instead of scanning the address.
    fn letters(&self) -> Option<String>;
    fn take(&self) -> Option<Sent>;
}

impl OtherDevice for FromPhone {
    fn address(&self) -> String {
        FromPhone::address(self).to_string()
    }
    fn letters(&self) -> Option<String> {
        self.code().map(str::to_string)
    }
    fn take(&self) -> Option<Sent> {
        FromPhone::take(self)
    }
}

/// How long a sign-in waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waits {
    /// For Crumpet Browser to say that it knows what is asked of it.
    pub starts_within: Duration,
    /// For the person, in Crumpet Browser or on another device.
    pub answers_within: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Waits { starts_within: Duration::from_secs(25), answers_within: Duration::from_secs(600) }
    }
}

pub fn no_browser() -> String {
    "Crumpet Browser, which a remote can drive, is not on this device. The sign-in window is opening instead.".into()
}

pub fn browser_needs_pin() -> String {
    "Crumpet Browser, which a remote can drive, is not on this device, and installing it needs the device's PIN. The sign-in window is opening instead.".into()
}

pub fn browser_failed(why: &Error) -> String {
    format!("Crumpet Browser could not be used to sign in ({why}). The sign-in window is opening instead.")
}

/// An account, whichever store's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Account {
    Steam(SteamAccount),
    Gog(GogAccount),
    Epic(EpicAccount),
}

impl Account {
    pub fn shop(&self) -> Shop {
        match self {
            Account::Steam(_) => Shop::Steam,
            Account::Gog(_) => Shop::Gog,
            Account::Epic(_) => Shop::Epic,
        }
    }

    /// How many games are in it. (Steam's list does not tell games from tools.)
    pub fn owned(&self) -> usize {
        match self {
            Account::Steam(account) => account.owned.len(),
            Account::Gog(account) => account.owned.len(),
            Account::Epic(account) => account.owned.len(),
        }
    }

    fn put(self, library: &mut Library) {
        match self {
            Account::Steam(account) => library.steam = Some(account),
            Account::Gog(account) => library.gog = Some(account),
            Account::Epic(account) => library.epic = Some(account),
        }
    }
}

/// Somebody signed in, and nothing of it is kept yet: for [`keep`], or, where the sign-in was
/// stopped meanwhile, for nobody.
#[derive(PartialEq, Eq)]
pub struct SignedIn {
    pub account: Account,
    /// The store's key to the account, for where sign-ins are kept and nowhere else.
    key: Option<String>,
    /// Steam's page in the sign-in window gave it, so the session there is this account's.
    /// (Of no matter to the other stores, and not said for them.)
    in_window: bool,
}

/// (Without the key: what is printed may end in a log.)
impl std::fmt::Debug for SignedIn {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("SignedIn").field("account", &self.account).finish_non_exhaustive()
    }
}

/// How [`ask`] ended.
pub struct Asked {
    /// `None` where the person closed the page or stopped waiting: nothing changes.
    pub answer: Result<Option<SignedIn>>,
    /// Held until the account is kept, or is known not to be: meanwhile no other Crumpet app
    /// takes what the window holds for something left over. Dropped before
    /// [`came_to_nothing`], which waits for no one.
    pub turn: Option<Turn>,
}

/// Sign in, and learn what the person owns.
pub fn ask(shop: Shop, way: Way, with: &dyn Asks) -> Asked {
    let turn = window::signing_in(&shop.session(with.dirs()));
    // Nothing of an earlier try is left to be taken for this one's answer.
    forget_hand_back(with.dirs(), shop);
    let answer = match asked(shop, way, with) {
        Err(Error::Cancelled) => Ok(None),
        answer => answer,
    };
    Asked { answer, turn }
}

fn asked(shop: Shop, way: Way, with: &dyn Asks) -> Result<Option<SignedIn>> {
    let line = match way {
        Way::Elsewhere => match shop {
            Shop::Steam => return Ok(in_steams_app(with)?.map(SignedIn::from)),
            Shop::Gog => elsewhere(What::Gog, with)?,
            Shop::Epic => elsewhere(What::Epic, with)?,
        },
        Way::Browser => match in_browser(shop, with) {
            Ok(Answer::Steams(account)) => return Ok(Some(account.into())),
            Ok(Answer::Line(line)) => Some(line),
            Ok(Answer::No) => None,
            Err(why) => {
                with.step(Step::WindowInstead(why));
                in_window(shop, with)?
            }
        },
        Way::Window => in_window(shop, with)?,
    };
    let Some(line) = line else { return Ok(None) };
    let (http, dirs) = (with.http(), with.dirs());
    let mut going = || with.going();
    let signed_in = match shop {
        Shop::Steam => {
            let account = steam_account::parse(&line);
            let account = account.ok_or_else(|| Error::Parse("Steam's answer could not be read.".into()))?;
            // (Crumpet Browser's answer and the Steam app's came back above.)
            SignedIn { account: Account::Steam(account), key: None, in_window: true }
        }
        Shop::Gog => {
            let (account, key) = gog_account::library(http.as_ref(), &line)?;
            SignedIn { account: Account::Gog(account), key: Some(key), in_window: false }
        }
        Shop::Epic => {
            let (key, account) = legendary::sign_in(http.as_ref(), dirs, &line, &mut going)?;
            SignedIn { account: Account::Epic(account), key: Some(key), in_window: false }
        }
    };
    Ok(Some(signed_in))
}

/// From the Steam app or Crumpet Browser. (Steam gives no key.)
impl From<SteamAccount> for SignedIn {
    fn from(account: SteamAccount) -> SignedIn {
        SignedIn { account: Account::Steam(account), key: None, in_window: false }
    }
}

/// The store's page in the window: what it handed back, as the store's own part of
/// [`asked`] reads it.
fn in_window(shop: Shop, with: &dyn Asks) -> Result<Option<String>> {
    if !with.going() {
        return Ok(None);
    }
    let (session, config) = (shop.session(with.dirs()), &with.dirs().config);
    // Whoever signed out left their session for the key Steam made to be taken away with. This
    // may be somebody else, who is not to come in as them, nor to lose a key of their own.
    if shop == Shop::Steam && steam_key::owed(config, None, window::session_kept(&session)) == steam_key::Owed::Ask {
        window::must_go(&session)?;
        steam_key::no_session_for_it(config);
    }
    window::begin(&session)?;
    let Some(line) = with.window(shop.site(), &session)? else { return Ok(None) };
    if shop != Shop::Gog {
        return Ok(Some(line));
    }
    let code = gog_account::code_of(&line).ok_or_else(|| Error::Parse("GOG's answer could not be read.".into()))?;
    Ok(Some(code))
}

/// What Crumpet Browser said.
enum Answer {
    Line(String),
    Steams(SteamAccount),
    No,
}

/// The store's page in Crumpet Browser. The one-time code it ends with comes back in a file
/// that only this person can read, which is gone once it was read. An error says why the
/// window opens instead.
fn in_browser(shop: Shop, with: &dyn Asks) -> std::result::Result<Answer, String> {
    let browser = with.browser()?;
    // (Stopped while it was being fetched.)
    if !with.going() {
        return Ok(Answer::No);
    }
    let answered = (|| {
        let folder = hand_backs(with.dirs());
        window::private_folder(&folder)?;
        let file = folder.join(format!("{}.json", shop.site())); // (not shown)
        let args = match shop {
            Shop::Steam => steam_account::browser_args(&file),
            Shop::Gog => gog_account::browser_args(&file),
            Shop::Epic => epic_account::browser_args(&file),
        };
        with.start(&browser.program, &browser.args_writing(&args, &folder))?;
        let going = || with.going();
        let Waits { starts_within, answers_within } = with.waits();
        if shop == Shop::Steam {
            // (Older ones than know any other store know Steam, and do not say so first.)
            let account = steam_account::await_hand_back(&file, answers_within, &going)?;
            return Ok(Some(account.map_or(Answer::No, Answer::Steams)));
        }
        Ok(match gog_account::await_hand_back(&file, starts_within, answers_within, &going)? {
            HandedBack::Code(line) => Some(Answer::Line(line)),
            HandedBack::Declined => Some(Answer::No),
            HandedBack::NotUnderstood => None,
        })
    })();
    forget_hand_back(with.dirs(), shop);
    match answered {
        Ok(Some(answer)) => Ok(answer),
        Ok(None) => Err(shop.older_browser().into()),
        Err(Error::Cancelled) => Ok(Answer::No),
        Err(why) => Err(browser_failed(&why)),
    }
}

fn hand_backs(dirs: &Dirs) -> PathBuf {
    dirs.cache.join("hand-back") // (not shown)
}

/// Remove what Crumpet Browser may have left of a sign-in: before asking, once the answer
/// was read, and when nobody waits any more. One that answers late, to nobody, must not leave
/// a code lying there.
pub fn forget_hand_back(dirs: &Dirs, shop: Shop) {
    let file = hand_backs(dirs).join(format!("{}.json", shop.site())); // (not shown)
    let _ = std::fs::remove_file(file.with_extension("json.asked")); // (not shown)
    let _ = std::fs::remove_file(file);
}

/// From another device, through the page of Crumpet's that seals what the store's ends with
/// for this device alone (see [`crumpet_fetch_accounts::phone`]).
fn elsewhere(what: What, with: &dyn Asks) -> Result<Option<String>> {
    let look = with.translated("Scan the code on your TV to sign in.");
    let done = with.translated("Sent. Look at your TV.");
    let waiting = with.other_device(what, &look, &done);
    if !with.going() {
        return Ok(None);
    }
    with.step(match &waiting {
        Some(waiting) => Step::Codes { address: waiting.address(), letters: waiting.letters() },
        None => Step::NoOtherDevice,
    });
    let answer =
        sent(&|| waiting.as_ref().and_then(|waiting| waiting.take()), &|| with.going(), with.waits().answers_within)?;
    if answer.is_some() {
        with.step(Step::Answered);
    }
    Ok(answer)
}

/// How many answers that were not sealed for this device are passed over.
const MADE_UP: usize = 20;

/// Wait for what another device sends. Only what this device's own key sealed is taken for an
/// answer: anything else (made up by someone who saw the address go by) is passed over, a few
/// times, and the real one waited for.
fn sent(take: &dyn Fn() -> Option<Sent>, going: &dyn Fn() -> bool, patience: Duration) -> Result<Option<String>> {
    let started = Instant::now();
    let mut made_up = 0;
    while going() {
        match take() {
            Some(Sent::Answer(answer)) => return Ok(Some(answer)),
            Some(Sent::MadeUp) => {
                made_up += 1;
                if made_up >= MADE_UP {
                    return Err(Error::Unsupported(
                        "What came from your phone was not sealed for this device. Scan the code again.".into(),
                    ));
                }
                continue;
            }
            None => {}
        }
        if started.elapsed() > patience {
            return Err(Error::Unsupported("Nothing came from your phone. Try again.".into()));
        }
        std::thread::sleep(Duration::from_millis(if cfg!(test) { 5 } else { 300 }));
    }
    Ok(None)
}

/// By Steam's own code, scanned with the Steam app and approved there.
fn in_steams_app(with: &dyn Asks) -> Result<Option<SteamAccount>> {
    const LONGEST: Duration = Duration::from_secs(300);
    let http = with.http();
    let mut session = steam_qr::start(http.as_ref(), with.app())?;
    let (mut shown, mut was_scanned, began) = (String::new(), false, Instant::now());
    loop {
        if !with.going() {
            return Ok(None);
        }
        if session.challenge_url != shown {
            shown = session.challenge_url.clone();
            with.step(Step::Codes { address: shown.clone(), letters: phone::steams_code(&shown) });
        }
        // In short steps, so that being stopped is noticed at once.
        let until = Instant::now() + Duration::from_secs(session.interval);
        while Instant::now() < until {
            if !with.going() {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        match steam_qr::poll(http.as_ref(), &mut session)? {
            Poll::Done(account) => return Ok(Some(account)),
            Poll::Expired => {
                return Err(Error::Unsupported(
                    "The code ran out, or the sign-in was refused in the Steam app. Try again.".into(),
                ))
            }
            Poll::Waiting { .. } if began.elapsed() > LONGEST => {
                return Err(Error::Unsupported(
                    "Nobody scanned the code in five minutes. Try again when you are ready.".into(),
                ))
            }
            Poll::Waiting { scanned } if scanned != was_scanned => {
                was_scanned = scanned;
                with.step(Step::Scanned(scanned));
            }
            Poll::Waiting { .. } => {}
        }
    }
}

/// Changes the library that every Crumpet app shares and writes it down: an error where it
/// could not be written.
pub type Save<'a> = &'a dyn Fn(&mut dyn FnMut(&mut Library)) -> Result<()>;

/// What is still to be done once an account is kept.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// A Steam Web API key that a Crumpet app made for the account before is still on that
    /// account: the person is told ([`KEY_STAYS`]).
    pub key_stays: bool,
}

/// A key could not be taken away on Steam.
pub const KEY_STAYS: &str = "A Steam Web API key Crumpet made may still be on your Steam account. You can remove it on Steam's own page for it.";

/// The key goes where sign-ins are kept and what is owned to the library: both, or neither. An
/// error where that could not be, and nobody is signed in.
pub fn keep(signed_in: SignedIn, dirs: &Dirs, keeper: &Keeper, save: Save) -> Result<Kept> {
    let SignedIn { account, key, in_window } = signed_in;
    let shop = account.shop();
    let mut kept = Kept::default();
    let name = shop.key();
    let steam = match &account {
        Account::Steam(steam) => Some((steam.steamid.clone(), steam.played.clone())),
        _ => None,
    };
    let put = match (name, &key) {
        (Some(name), Some(key)) => keeper.put(name, key),
        _ => Ok(()),
    };
    let mut before = None;
    let written = put.and_then(|()| {
        let (mut account, owed) = (Some(account), keeper.owed());
        save(&mut |library| {
            let Some(account) = account.take() else { return };
            before = shop.account(library);
            account.put(library);
            library.sign_ins.signed_out = owed.clone();
        })
    });
    if let Err(why) = written {
        // (A keyring that did not answer may yet take it: that it is to be forgotten is
        // written down, where that can be.) The key from before is written over, or may be, so
        // nobody is signed in now; but Steam has none, and whoever was signed in there still is.
        if let Some(name) = name {
            keeper.forget(name);
        }
        let owed = keeper.owed();
        let _ = save(&mut |library| {
            shop.sign_out_of(library);
            if let Some(before @ Account::Steam(_)) = before.take() {
                before.put(library);
            }
            library.sign_ins.signed_out = owed.clone();
        });
        return Err(why);
    }
    // (Asked before it is over: what a sign-in in the window left half done is nobody's.)
    let half_done = window::was_begun(&shop.session(dirs));
    window::ended(&shop.session(dirs));
    if let Some((steamid, played)) = steam {
        let before = match &before {
            Some(Account::Steam(before)) => Some(before.steamid.as_str()),
            _ => None,
        };
        if !in_window {
            not_anothers_session(&steamid, before, half_done, dirs);
        }
        kept.key_stays = of_another_account(&steamid, before, dirs, keeper);
        // (A keyring that would not forget that key is told at the next start.)
        let owed = keeper.owed();
        if !owed.is_empty() {
            let _ = save(&mut |library| library.sign_ins.signed_out = owed.clone());
        }
        // How long each game was played, where Steam said, beside what the Steam app's own
        // files here say.
        let hours = steams_hours(dirs);
        let _ = match played.is_empty() {
            true => std::fs::remove_file(&hours).map_err(Error::from),
            false => steam_played::keep(&hours, &played),
        };
    }
    Ok(kept)
}

/// Where what a sign-in to Steam learnt of the person's hours is kept.
pub fn steams_hours(dirs: &Dirs) -> PathBuf {
    dirs.config.join("steam-played.json") // (not shown)
}

/// Whoever signed in with the Steam app or in Crumpet Browser may find somebody else's session
/// in the window: of the account before, left for a key to be taken away with, or of a sign-in
/// there that did not come to its end. It goes, or a
/// review of theirs would be posted as the one before. (One that is nobody's known here, which
/// a review was posted with, stays.)
fn not_anothers_session(steamid: &str, before: Option<&str>, half_done: bool, dirs: &Dirs) {
    let (session, config) = (Shop::Steam.session(dirs), &dirs.config);
    if !window::session_kept(&session) {
        return;
    }
    let of_another = |whose: &str| !whose.is_empty() && whose != steamid;
    let theirs = half_done
        || before.is_some_and(of_another)
        || steam_key::kept(config).is_some_and(|key| of_another(&key.account))
        || steam_key::owed(config, Some(steamid), true) == steam_key::Owed::Tell;
    if theirs {
        let _ = window::must_go(&session);
        steam_key::no_session_for_it(config);
    }
}

/// The Steam Web API key that is kept, where it is for another account than the one that has
/// just signed in: it is never used for this one, and is forgotten. Says whether a Crumpet app
/// had Steam make it. (The window is signed in as the new account by now, or as nobody, and
/// cannot take it away there.)
fn of_another_account(steamid: &str, before: Option<&str>, dirs: &Dirs, keeper: &Keeper) -> bool {
    let Some(kept) = steam_key::kept(&dirs.config) else { return false };
    // (An old note does not say whose it is: it is that of whoever was signed in.)
    let whose = if kept.account.is_empty() { before.unwrap_or(steamid) } else { &kept.account };
    if whose == steamid {
        return false;
    }
    keeper.forget(secrets::STEAM_KEY);
    let made = steam_key::forget(&dirs.config);
    steam_key::settled(&dirs.config);
    made
}

/// What is still to be done once somebody has signed out here, for [`after_sign_out`].
#[derive(Debug)]
pub struct SignedOut {
    shop: Shop,
    /// A Crumpet app had Steam make a key for the account, which is now to be taken away
    /// there. That is asked in the window (`steam-key-revoke`), so its session is left alone
    /// until the app has done so and calls [`SignInWindow::sign_out`] itself.
    pub revoke: bool,
}

/// Forget the account on this device. The games that are here stay. Quick: what takes a while
/// is [`after_sign_out`]. An error where it could not be written down: the person is then
/// still signed in.
pub fn sign_out(shop: Shop, dirs: &Dirs, keeper: &Keeper, window: &SignInWindow, save: Save) -> Result<SignedOut> {
    forget_hand_back(dirs, shop);
    window.close();
    // Steam's own key to the account is no sign-in, and goes with it all the same.
    let has_steam_key = shop == Shop::Steam && steam_key::kept(&dirs.config).is_some();
    let names = shop.key().into_iter().chain(has_steam_key.then_some(secrets::STEAM_KEY));
    let keys: Vec<(&'static str, Option<String>)> = names.map(|name| (name, keeper.take(name))).collect();
    // Before the library is written, which says what the keyring could not be told to forget.
    for (name, _) in &keys {
        keeper.forget(name);
    }
    let owed = keeper.owed();
    let mut was = None;
    let written = save(&mut |library| {
        was = shop.account(library);
        shop.sign_out_of(library);
        library.sign_ins.signed_out = owed.clone();
    });
    if let Err(why) = written {
        for (name, key) in &keys {
            // The key is what a second try needs. Where it cannot be kept again, only what is
            // owed is taken back.
            if key.as_ref().is_none_or(|key| keeper.put(name, key).is_err()) {
                keeper.not_forgotten(name);
            }
        }
        let owed = keeper.owed();
        // (In the app's own copy at least, which is what it shows.)
        let _ = save(&mut |library| {
            if let Some(account) = was.take() {
                account.put(library);
            }
            library.sign_ins.signed_out = owed.clone();
        });
        return Err(why);
    }
    window::ended(&shop.session(dirs));
    let mut revoke = false;
    if shop == Shop::Steam {
        let _ = std::fs::remove_file(steams_hours(dirs));
        revoke = has_steam_key && steam_key::forget(&dirs.config);
    }
    if !revoke {
        window.sign_out(&shop.session(dirs));
    }
    my_games::forget(&dirs.cache, shop.kind());
    Ok(SignedOut { shop, revoke })
}

/// The rest of a sign-out, which waits for others: the window's session with the store goes, and
/// what the store's helper program noted of the account. An error is for the person to hear.
pub fn after_sign_out(signed_out: SignedOut, dirs: &Dirs, window: &SignInWindow) -> Result<()> {
    let SignedOut { shop, revoke } = signed_out;
    if shop == Shop::Epic {
        legendary::signed_out(dirs);
    }
    match revoke {
        true => Ok(()),
        false => window.settle(shop.site(), &shop.session(dirs)),
    }
}

/// After a sign-in that failed or was stopped, and at every start, for one the app was closed
/// in the middle of: with nobody signed in, neither the window's session nor what the store's
/// helper program noted of the account stays, or the next person to press "Sign in" would come
/// in as the one before. `library` is the file every Crumpet app shares: another may have
/// signed in meanwhile. (Only what a sign-in left: the session a review was posted with, and
/// one that a key is still to be taken away with, are none of its business.)
pub fn came_to_nothing(shop: Shop, dirs: &Dirs, library: &Path, window: &SignInWindow) -> Result<()> {
    let session = shop.session(dirs);
    // Crumpet Browser may have answered after nobody waited any more. (Where another sign-in is
    // under way, the answer is for that one.)
    if let Some(_turn) = window::signing_in(&session) {
        forget_hand_back(dirs, shop);
    }
    // (Epic's is opened for nothing else.)
    let left = window::session_kept(&session) && (shop == Shop::Epic || window::was_begun(&session));
    if !left && (shop != Shop::Epic || !legendary::home(dirs).exists()) {
        return Ok(());
    }
    let nobody = || match Library::open(library) {
        (library, Opened::Read | Opened::Fresh) => !shop.signed_in(&library),
        _ => false,
    };
    window.came_to_nothing(shop.site(), &session, nobody, || {
        window::ended(&session);
        forget_hand_back(dirs, shop);
        if shop == Shop::Epic {
            legendary::signed_out(dirs);
        }
    })
}

/// How long what is owned is taken as known before the store is asked again.
pub const OWNED_FOR: Duration = Duration::from_secs(6 * 60 * 60);

/// What the person owns now: a game got on the store's own site, this week's free one say, is
/// then here to install. For Epic, whose account is signed in to for good; `None` for the others.
pub fn owned_again(
    shop: Shop,
    http: &dyn Http,
    dirs: &Dirs,
    keeper: &Keeper,
    going: &mut dyn FnMut() -> bool,
) -> Result<Option<Account>> {
    Ok(match shop {
        Shop::Epic => Some(Account::Epic(legendary::library(http, dirs, keeper, going)?)),
        Shop::Steam | Shop::Gog => None,
    })
}

/// Write down what [`owned_again`] answered. Says whether that is news: not where nothing
/// changed, nor where the person has signed out meanwhile, here or in another Crumpet app.
pub fn keep_owned(account: Account, save: Save) -> Result<bool> {
    let (shop, mut news) = (account.shop(), false);
    let mut account = Some(account);
    save(&mut |library| {
        let known = shop.account(library);
        if let Some(account) = account.take().filter(|account| known.is_some() && known.as_ref() != Some(account)) {
            account.put(library);
            news = true;
        }
    })?;
    Ok(news)
}

/// Does the store no longer know the sign-in? The person is told then; anything else that
/// goes wrong when asking again is passed over, and tried another time.
pub fn sign_in_again(why: &Error) -> bool {
    said::sign_in_to_epic_again().to_string() == why.to_string()
}

#[cfg(all(test, unix))]
mod tests;
