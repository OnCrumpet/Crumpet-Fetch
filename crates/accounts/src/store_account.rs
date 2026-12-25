//! Signing in to a signed store the person added, and what follows from it: which of
//! its apps they bought, fetching those, and writing a review there.
//!
//! The sign-in is the "device flow" (RFC 8628), as with GitHub: the store hands out a
//! short code, the person types it on the store's own page on any device, and Crumpet
//! hears when they have. No password passes through here, and a TV needs no keyboard.
//! Where to ask is in the store's signed file and nowhere else (`source::live`), so a
//! server somebody broke into cannot have the sign-in sent elsewhere. All of it is on one
//! server, the page the code is typed on too: a store that showed the page of another
//! site would have the person let it in there.
//!
//! [Tried against a made-up store only: no real one uses the format yet.]

use crate::secrets::{Keeper, ADDED_STORES};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::{url_encode, Http};
use crumpet_fetch::source::live::{self, AddedStore, Bought, Live, SignIn};
use crumpet_fetch::told::Told;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What to show, and what to ask the store with.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Code {
    device_code: String,
    /// The short code the person types.
    pub user_code: String,
    /// Where they type it.
    pub verification_uri: String,
    /// The same with the code in it, for a phone to scan.
    #[serde(default)]
    pub verification_uri_complete: String,
    #[serde(default = "five")]
    pub interval: u64,
    #[serde(default = "ten_minutes")]
    pub expires_in: u64,
}

fn five() -> u64 {
    5
}

fn ten_minutes() -> u64 {
    600
}

/// Where a sign-in stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poll {
    /// Not approved yet: ask again after the interval.
    Pending,
    /// Asked too often: wait this many seconds between questions from now on.
    SlowDown(u64),
    /// Approved, and kept.
    Done,
    Denied,
    Expired,
}

/// One store's sign-in, as it is kept, by the store's `id`.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    access: String,
    refresh: String,
    /// When `access` stops working, in seconds since 1970. 0: the store did not say.
    until: u64,
    /// The address it was given out by: a sign-in is shown only where it came from.
    from: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Answer {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
    interval: u64,
    error: String,
    error_description: String,
}

/// All stores' sign-ins are kept in one place: held while one of them is changed, and
/// never while a store is asked.
static KEEPING: Mutex<()> = Mutex::new(());

/// By the store's id, held while its sign-in is renewed: a store may take back the old
/// key when it hands out a new one. One for each, so that a slow store holds up only
/// itself.
static RENEWING: Mutex<BTreeMap<String, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());

fn renewing(id: &str) -> Arc<Mutex<()>> {
    RENEWING.lock().unwrap_or_else(|e| e.into_inner()).entry(id.to_string()).or_default().clone()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs()
}

fn sign_in_of(store: &AddedStore) -> Result<&SignIn> {
    store.live.sign_in.as_ref().ok_or_else(|| Error::Unsupported(format!("{} has no accounts.", store.name)))
}

/// An address to show or open: the store's own word, and only an `https` page. (Or on
/// this device, for whoever is building a store.)
fn page_ok(url: &str) -> bool {
    let here = ["http://127.0.0.1:", "http://localhost:"].iter().any(|here| url.starts_with(here));
    crumpet_fetch::source::own::valid_address(url) && (here || url.starts_with("https://"))
}

/// Ask the store for a code.
pub fn start(http: &dyn Http, store: &AddedStore) -> Result<Code> {
    let sign_in = sign_in_of(store)?;
    let mut body = format!("client_id={}", url_encode(&sign_in.client_id));
    if !sign_in.scope.is_empty() {
        body.push_str(&format!("&scope={}", url_encode(&sign_in.scope)));
    }
    let odd = || Error::Parse(format!("{}'s sign-in did not answer as it should.", store.name));
    let mut code: Code = serde_json::from_str(&http.ask_form(&sign_in.device, &body)?).map_err(|_| odd())?;
    let plain = code.user_code.chars().all(|c| c.is_ascii_graphic()) && (1..=20).contains(&code.user_code.len());
    if !plain || code.device_code.is_empty() || !page_ok(&code.verification_uri) {
        return Err(odd());
    }
    let own = |page: &str| live::server(page) == live::server(&sign_in.token);
    if !own(&code.verification_uri) {
        return Err(Told::new(format!("{}'s sign-in can't be used.", store.name))
            .detail(format!(
                "It sends you to {} to type the code, which is not the store's own server.",
                live::server(&code.verification_uri)
            ))
            .into());
    }
    if !page_ok(&code.verification_uri_complete) || !own(&code.verification_uri_complete) {
        code.verification_uri_complete = String::new();
    }
    code.interval = code.interval.clamp(1, 60);
    code.expires_in = code.expires_in.clamp(1, 60 * 60);
    Ok(code)
}

/// Ask whether the person has typed the code yet; the sign-in is kept once they have.
pub fn poll(http: &dyn Http, keeper: &Keeper, store: &AddedStore, code: &Code) -> Result<Poll> {
    let sign_in = sign_in_of(store)?;
    let body = format!(
        "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code&device_code={}&client_id={}",
        url_encode(&code.device_code),
        url_encode(&sign_in.client_id)
    );
    let answer: Answer = serde_json::from_str(&http.ask_form(&sign_in.token, &body)?)?;
    if !answer.access_token.is_empty() {
        keep(keeper, &store.id, Some(kept_from(sign_in, answer, String::new())), None)?;
        return Ok(Poll::Done);
    }
    Ok(match answer.error.as_str() {
        "authorization_pending" => Poll::Pending,
        "slow_down" => Poll::SlowDown(answer.interval.max(code.interval + 5).min(120)),
        "access_denied" => Poll::Denied,
        "expired_token" => Poll::Expired,
        other => return Err(refused(store, other, &answer.error_description)),
    })
}

fn refused(store: &AddedStore, code: &str, words: &str) -> Error {
    let why: String = if words.trim().is_empty() { code } else { words }.trim().chars().take(300).collect();
    Told::new(format!("{} did not sign you in.", store.name)).detail(why).into()
}

fn kept_from(sign_in: &SignIn, answer: Answer, before: String) -> Kept {
    let until = if answer.expires_in == 0 { 0 } else { now().saturating_add(answer.expires_in) };
    // One that sends no new lasting key means the old one to go on.
    let refresh = if answer.refresh_token.is_empty() { before } else { answer.refresh_token };
    Kept { access: answer.access_token, refresh, until, from: sign_in.token.clone() }
}

fn all(keeper: &Keeper) -> BTreeMap<String, Kept> {
    keeper.take(ADDED_STORES).and_then(|kept| serde_json::from_str(&kept).ok()).unwrap_or_default()
}

/// `instead`: only where this is still the sign-in that is kept, which is said. The
/// person may have signed out, or in anew, while the store was asked.
fn keep(keeper: &Keeper, id: &str, kept: Option<Kept>, instead: Option<&Kept>) -> Result<bool> {
    let _alone = KEEPING.lock().unwrap_or_else(|e| e.into_inner());
    // (A keyring that does not answer is not one with nothing in it: writing then would
    // lose the other stores' sign-ins.)
    let was = keeper.look(ADDED_STORES);
    let was = was.ok_or_else(|| Error::Unsupported("The system's keyring did not answer.".into()))?;
    let mut all: BTreeMap<String, Kept> = was.and_then(|kept| serde_json::from_str(&kept).ok()).unwrap_or_default();
    if instead.is_some_and(|instead| all.get(id) != Some(instead)) {
        return Ok(false);
    }
    match kept {
        Some(kept) => all.insert(id.to_string(), kept),
        None if !all.contains_key(id) => return Ok(true),
        None => all.remove(id),
    };
    if all.is_empty() {
        keeper.forget(ADDED_STORES);
        return Ok(true);
    }
    keeper.put(ADDED_STORES, &serde_json::to_string(&all)?).map(|()| true)
}

fn kept_for(keeper: &Keeper, store: &AddedStore) -> Option<Kept> {
    let token = &store.live.sign_in.as_ref()?.token;
    all(keeper).remove(&store.id).filter(|kept| kept.from == *token)
}

/// Whether the person is signed in there. Asks the keyring, not the store.
pub fn signed_in(keeper: &Keeper, store: &AddedStore) -> bool {
    kept_for(keeper, store).is_some()
}

/// Sign out there: the sign-in is forgotten on this device.
pub fn sign_out(keeper: &Keeper, store: &AddedStore) -> Result<()> {
    forget(keeper, &store.id)
}

/// The same by the store's `own::Added::id`, for one that is taken out: whether or not it
/// can be reached. (Not where `Catalog::forget_store` says another Crumpet app has it.)
pub fn forget(keeper: &Keeper, id: &str) -> Result<()> {
    keep(keeper, id, None, None).map(|_| ())
}

fn sign_in_first(store: &str) -> Error {
    Told::new(format!("Sign in to {store} first.")).into()
}

/// A key that works now, renewed where the old one has run out or `anew` is asked for.
fn working(http: &dyn Http, keeper: &Keeper, store: &AddedStore, anew: bool) -> Result<String> {
    let turn = renewing(&store.id);
    let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept_for(keeper, store).ok_or_else(|| sign_in_first(&store.name))?;
    let good = kept.until == 0 || kept.until > now() + 60;
    if good && !anew {
        return Ok(kept.access);
    }
    let sign_in = sign_in_of(store)?;
    if kept.refresh.is_empty() {
        keep(keeper, &store.id, None, Some(&kept))?;
        return Err(sign_in_first(&store.name));
    }
    let body = format!(
        "grant_type=refresh_token&refresh_token={}&client_id={}",
        url_encode(&kept.refresh),
        url_encode(&sign_in.client_id)
    );
    let answer: Answer = serde_json::from_str(&http.ask_form(&sign_in.token, &body)?)?;
    if answer.access_token.is_empty() {
        // The store ended it: said once, and not asked with again. (Or it was used up by
        // another Crumpet app, or the person signed in anew: there is a new one then.)
        if answer.error == "invalid_grant" {
            keep(keeper, &store.id, None, Some(&kept))?;
            return kept_for(keeper, store).map(|kept| kept.access).ok_or_else(|| sign_in_first(&store.name));
        }
        return Err(refused(store, &answer.error, &answer.error_description));
    }
    let new = kept_from(sign_in, answer, kept.refresh.clone());
    let access = new.access.clone();
    match keep(keeper, &store.id, Some(new), Some(&kept))? {
        true => Ok(access),
        false => kept_for(keeper, store).map(|kept| kept.access).ok_or_else(|| sign_in_first(&store.name)),
    }
}

/// Do something there as the person: with the key that is kept, and once more with a
/// new one where the store no longer takes it.
fn as_the_person<T>(
    http: &dyn Http,
    keeper: &Keeper,
    store: &AddedStore,
    ask: impl Fn(&str) -> Result<T>,
) -> Result<T> {
    match ask(&working(http, keeper, store, false)?) {
        Err(Error::Status { code: 401, .. }) => ask(&working(http, keeper, store, true)?),
        done => done,
    }
}

/// What the person has bought there, and the name of their account.
pub fn owned(http: &dyn Http, keeper: &Keeper, store: &AddedStore) -> Result<(BTreeSet<String>, String)> {
    if store.live.owned.is_empty() {
        return Ok(Default::default());
    }
    as_the_person(http, keeper, store, |access| live::owned(http, &store.live, access))
}

/// What the person bought at each of the stores they are signed in to, by its short name.
pub type AllOwned = BTreeMap<String, BTreeSet<String>>;

/// The same for `Catalog::set_stores_owned`, and the names of the stores that did not
/// answer: what was bought there is not known, which is to be said, for its apps look
/// like ones that are for sale.
pub fn all_owned(http: &dyn Http, keeper: &Keeper, stores: &[AddedStore]) -> (AllOwned, Vec<String>) {
    let sell = stores.iter().filter(|store| store.live.sells());
    // (The keyring is asked once for all of them, and not at all where none sells.)
    let mut sell = sell.peekable();
    if sell.peek().is_none() || all(keeper).is_empty() {
        return Default::default();
    }
    let (mut known, mut silent) = (AllOwned::new(), Vec::new());
    for store in sell.filter(|store| signed_in(keeper, store)) {
        match owned(http, keeper, store) {
            Ok((apps, _)) => {
                known.insert(store.slug.clone(), apps);
            }
            Err(_) => silent.push(store.name.clone()),
        }
    }
    (known, silent)
}

/// Post a review there. `app` is the app's id at the store.
pub fn write_review(
    http: &dyn Http,
    keeper: &Keeper,
    store: &AddedStore,
    app: &str,
    draft: &crumpet_fetch::reviewing::Draft,
    version: &str,
    language: &str,
) -> Result<()> {
    as_the_person(http, keeper, store, |access| {
        live::write_review(http, &store.live, access, app, draft, version, language)
    })
}

/// A sign-in lent to the install that is about to start, as GOG's is
/// (`gog_account::lend`): kept in memory only, and taken back when it is over.
#[must_use = "it is taken back when this is dropped"]
pub struct Loan(Option<String>);

impl Drop for Loan {
    fn drop(&mut self) {
        let Some(store) = &self.0 else { return };
        let mut lent = lent();
        if let Some(at) = lent.iter().position(|lent| lent.store == *store) {
            lent.remove(at);
        }
    }
}

struct Lent {
    store: String,
    live: Live,
    access: String,
}

/// One for each install going on: two can be at once, from one store or from two.
static LENT: Mutex<Vec<Lent>> = Mutex::new(Vec::new());

fn lent() -> std::sync::MutexGuard<'static, Vec<Lent>> {
    LENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lend the sign-in to the install of an app from this store.
fn lend(http: &dyn Http, keeper: &Keeper, store: &AddedStore) -> Result<Loan> {
    // Asked for something first, so that a key the store ended is renewed here, where
    // the keyring is at hand.
    owned(http, keeper, store)?;
    let access = working(http, keeper, store, false)?;
    lent().push(Lent { store: store.slug.clone(), live: store.live.clone(), access });
    Ok(Loan(Some(store.slug.clone())))
}

/// The same for whichever of these stores the file at `address` is from, for as long as
/// the loan is held: until the install is over. Nothing is lent for an ordinary file.
pub fn lend_for(http: &dyn Http, keeper: &Keeper, stores: &[AddedStore], address: &str) -> Result<Loan> {
    let Some(bought) = Bought::read(address) else { return Ok(Loan(None)) };
    let store = stores.iter().find(|store| store.slug == bought.store).ok_or_else(|| sign_in_first(&bought.store))?;
    lend(http, keeper, store)
}

/// Where a bought file can be fetched from now, by the sign-in that is lent.
pub fn file_address(http: &dyn Http, bought: &Bought) -> Result<String> {
    // (The last lent there is the newest key. Not held while the store is asked.)
    let lent =
        lent().iter().rfind(|lent| lent.store == bought.store).map(|lent| (lent.live.clone(), lent.access.clone()));
    let (live, access) = lent.ok_or_else(|| sign_in_first(&bought.store))?;
    live::file_address(http, &live, &access, bought).map_err(|e| match e {
        Error::Status { code: 402..=404, .. } => {
            Told::new("The store says you haven't bought this app.").detail(e.to_string()).into()
        }
        other => other,
    })
}

#[cfg(test)]
mod tests;
