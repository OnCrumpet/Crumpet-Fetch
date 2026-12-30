//! Signing in to a book server of the person's own (Audiobookshelf, Kavita, Komga, or any
//! OPDS catalogue, such as Calibre's), so that a book's page can say first that they have it
//! already (`crumpet_fetch::books::shelf`).
//!
//! | | what is kept | how it ends |
//! |---|---|---|
//! | Audiobookshelf | a sign-in of this device's own, which it renews | by signing out here |
//! | Komga | a key made for this device | here it is forgotten; in Komga's settings it is taken back |
//! | Kavita | the account's own key for reading apps | here it is forgotten |
//! | a catalogue | the name and password: catalogues know nothing else | here it is forgotten |
//!
//! All of it is kept with the other sign-ins (`secrets::BOOK_SERVERS`). Only for a catalogue
//! is a password kept, and a client says so before it asks for one ([`Found::keeps_password`]).
//! Crumpet reads what books there are, and nothing else.
//!
//! * Audiobookshelf: `POST /login`, `POST /auth/refresh`, `POST /logout`.
//! * Komga: `POST /api/v2/users/me/api-keys`.
//! * Kavita: `POST /api/Account/login`.
//!
//! None of them has a code to type on another device, as Jellyfin does. On a TV, the
//! person's phone is asked instead, as for any other sign-in (`phone`).
//!
//! [Run against Audiobookshelf 3.0.1, Kavita 0.9.2, Komga and Calibre-Web in containers on
//! 2026-12-29.]

use crate::secrets::{Keeper, BOOK_SERVERS};
use crate::sync::new_device_id;
use crumpet_fetch::books::shelf::{self, Server, Shelf, Software};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::{is_local, url_encode, Http};
use crumpet_fetch::told::Told;
use serde::Deserialize;
use std::path::Path;
use std::sync::Mutex;

/// Held while the list of servers is changed, and never while one is asked.
static KEEPING: Mutex<()> = Mutex::new(());
/// Held while Audiobookshelf's key is renewed and kept: each is good for one renewal, and two
/// at once would leave one of them with a key that is not.
static RENEWING: Mutex<()> = Mutex::new(());

/// The cookie Audiobookshelf hands out its longer key in.
const RENEWS: &str = "refresh_token="; // (not shown)

/// A server that answered at the address the person gave.
#[derive(Clone, PartialEq, Eq)]
pub struct Found {
    pub software: Software,
    pub name: String,
    pub address: String,
    /// It wants to know who asks. Without, [`sign_in`] takes no name and no password.
    pub signed: bool,
    /// The key that was in the address, which some apps are given whole.
    key: String,
}

/// (The key is left out, so that no log has it.)
impl std::fmt::Debug for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Found")
            .field("software", &self.software)
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl Found {
    /// The password stays on this device, because the server gives out no key in its place.
    pub fn keeps_password(&self) -> bool {
        self.signed && self.software == Software::Catalogue
    }
}

/// The ports these programs come with: Audiobookshelf, Kavita, Komga, Calibre-Web, Calibre.
const PORTS: [u16; 5] = [13378, 5000, 25600, 8083, 8080];

/// The addresses to try for what the person typed: "192.168.1.10", "nas:5000",
/// `https://books.example.org/kavita`. In the home, servers answer over http; elsewhere
/// only https is tried, whatever was typed.
fn addresses(typed: &str) -> Vec<String> {
    let typed = typed.trim();
    let typed = typed.split(['#', '?']).next().unwrap_or_default().trim_end_matches('/');
    if typed.is_empty() || typed.len() > 300 || typed.contains(|c: char| c.is_whitespace() || "@\"'<>\\".contains(c)) {
        return Vec::new();
    }
    if typed.starts_with("https://") || typed.starts_with("http://") {
        return vec![typed.to_string()];
    }
    if typed.contains("://") {
        return Vec::new();
    }
    let host = typed.split('/').next().unwrap_or_default();
    let ported = host.rsplit_once(':').is_some_and(|(_, port)| port.parse::<u16>().is_ok());
    let at_home = is_local(&format!("http://{typed}")) || !host.split(':').next().unwrap_or_default().contains('.');
    match (at_home, ported || typed.contains('/')) {
        (true, true) => vec![format!("http://{typed}"), format!("https://{typed}")],
        (true, false) => {
            let all = PORTS.iter().map(|port| format!("http://{typed}:{port}"));
            all.chain([format!("http://{typed}"), format!("https://{typed}")]).collect()
        }
        (false, _) => vec![format!("https://{typed}")],
    }
}

/// What is at this address? A device at home may run several of these, each at a port of its
/// own, and all of them are named.
pub fn look(http: &dyn Http, typed: &str) -> Result<Vec<Found>> {
    let tried = addresses(typed);
    let answers: Vec<Result<Option<Found>>> = std::thread::scope(|all| {
        let asked: Vec<_> = tried.iter().map(|address| all.spawn(move || what_is_at(http, address))).collect();
        asked.into_iter().map(|one| one.join().unwrap_or(Ok(None))).collect()
    });
    let mut found: Vec<Found> = Vec::new();
    let mut plain = None;
    for answer in answers {
        match answer {
            // (The same one may answer over http and https: the password goes over https.)
            Ok(Some(one)) => match found.iter().position(|known| at(&known.address) == at(&one.address)) {
                Some(before) if one.address.starts_with("https://") => found[before] = one,
                Some(_) => {}
                None => found.push(one),
            },
            Ok(None) => {}
            Err(e) => plain = Some(e),
        }
    }
    if !found.is_empty() {
        return Ok(found);
    }
    if let Some(e) = plain {
        return Err(e);
    }
    Err(Told::new("No book server answered there.")
        .detail("Type the address you open it with in a browser, such as 192.168.1.10:13378. For Calibre and others, the address of its OPDS catalogue works too. This device has to be on the same network, unless your server can be reached from outside.")
        .into())
}

fn at(address: &str) -> &str {
    address.split_once("://").map_or(address, |(_, rest)| rest)
}

/// Which of the programs answers at exactly this address, if any. An error is only that it
/// would have to be asked without encryption.
fn what_is_at(http: &dyn Http, address: &str) -> Result<Option<Found>> {
    let found = |software: Software, address: &str, signed: bool, key: &str| {
        Ok(Some(Found {
            software,
            name: software.name().to_string(),
            address: address.to_string(),
            signed,
            key: key.to_string(),
        }))
    };
    // Kavita shows its catalogue's address with the key in it.
    if let Some((site, key)) = address.split_once("/api/opds/") {
        let key = key.split('/').next().unwrap_or_default();
        return if plain(key) { found(Software::Kavita, site, false, key) } else { Ok(None) };
    }
    let get = |path: &str| http.get_private(&format!("{address}{path}"));
    let said = match get("/status") {
        Err(e @ Error::PlainHttp { .. }) => return Err(e),
        // (Nobody there: asking the same again six times would only take longer.)
        Err(Error::Network(_)) => return Ok(None),
        said => said.unwrap_or_default(),
    };
    let json = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap_or_default();
    // (Audiobookshelf answers on every page below its address: only what names it counts.)
    if json(&said)["app"] == "audiobookshelf" {
        return found(Software::Audiobookshelf, address, true, "");
    }
    if get("/api/v1/claim").is_ok_and(|said| json(&said)["isClaimed"].is_boolean()) {
        return found(Software::Komga, address, true, "");
    }
    let healthy = get("/api/health").is_ok_and(|said| said.trim().trim_matches('"').eq_ignore_ascii_case("ok"));
    if healthy && get("/api/Admin/exists").is_ok_and(|said| json(&said).is_boolean()) {
        return found(Software::Kavita, address, true, "");
    }
    // Any other: what was typed is a catalogue, or the site of one.
    let ends = if address.ends_with("/opds") { vec![String::new()] } else { vec!["/opds".into(), String::new()] };
    for end in ends {
        let root = format!("{address}{end}");
        match shelf::catalogue(http, &root, "") {
            Ok(feed) => {
                let one = found(Software::Catalogue, &root, false, "")?;
                return Ok(one.map(|one| Found { name: called(&feed.title, &root), ..one }));
            }
            Err(Error::Status { code: 401, .. }) if !end.is_empty() || root.ends_with("/opds") => {
                let one = found(Software::Catalogue, &root, true, "")?;
                return Ok(one.map(|one| Found { name: called("", &root), ..one }));
            }
            Err(_) => {}
        }
    }
    Ok(None)
}

/// What to call a catalogue: what it calls itself, or where it is.
fn called(title: &str, root: &str) -> String {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 60 {
        at(root).split('/').next().unwrap_or_default().to_string()
    } else {
        title.to_string()
    }
}

fn odd(name: &str) -> Error {
    Error::Parse(format!("{name}'s sign-in did not answer as it should."))
}

/// A key as these servers write them: it goes into addresses and headers.
fn plain(key: &str) -> bool {
    (8..=4096).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.=%".contains(&b))
}

/// Sign in with a name and a password, and keep what the server gives for them. Without
/// either where it wants none ([`Found::signed`]).
pub fn sign_in(http: &dyn Http, keeper: &Keeper, found: &Found, name: &str, password: &str) -> Result<Server> {
    let who = name.trim();
    let unsigned = |token: &str| Server {
        software: found.software,
        name: found.name.clone(),
        address: found.address.clone(),
        who: String::new(),
        token: token.to_string(),
    };
    let server = if !found.signed {
        unsigned(&found.key)
    } else {
        let asked = match found.software {
            Software::Audiobookshelf => audiobookshelf(http, found, who, password),
            Software::Komga => komga(http, found, who, password),
            Software::Kavita => kavita(http, found, who, password),
            Software::Catalogue => {
                let signed = basic(who, password);
                shelf::catalogue(http, &found.address, &signed).map(|_| signed)
            }
        };
        let token = asked.map_err(|e| refused(e, found))?;
        Server { who: who.to_string(), ..unsigned(&token) }
    };
    // (A key that was in the address is tried before it is kept.)
    if !found.key.is_empty() {
        let root = format!("{}/api/opds/{}", found.address, url_encode(&found.key));
        shelf::catalogue(http, &root, "").map_err(|e| shelf::told(e, &found.name, &found.address))?;
    }
    keep(keeper, &server)?;
    Ok(server)
}

fn refused(e: Error, found: &Found) -> Error {
    match e {
        Error::Status { code: 400 | 401 | 403, .. } => {
            let told = Told::new(format!("{} doesn't know this name and password.", found.name));
            // Calibre's own server asks in a way of its own over http, unless it is told not to.
            if found.software == Software::Catalogue {
                told.detail("If they are right and this is Calibre's own server, set its way of signing in to \"basic\" (Preferences, Sharing over the net, Advanced).").into()
            } else {
                told.into()
            }
        }
        Error::Status { code: 429, .. } => {
            Told::new(format!("{} was asked too often. Wait ten minutes, then try again.", found.name)).into()
        }
        e @ Error::Told(_) => e,
        e => shelf::told(e, &found.name, &found.address),
    }
}

/// What signs a request with a name and a password.
fn basic(name: &str, password: &str) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let both = format!("{name}:{password}");
    let mut out = String::from("Basic "); // (not shown)
    for three in both.as_bytes().chunks(3) {
        let number =
            three.iter().fold(0u32, |number, byte| (number << 8) | u32::from(*byte)) << (8 * (3 - three.len()));
        for at in 0..4 {
            let letter = LETTERS[(number >> (18 - 6 * at)) as usize & 63] as char;
            out.push(if at <= three.len() { letter } else { '=' });
        }
    }
    out
}

/// What Audiobookshelf answers a sign-in and a renewal with.
#[derive(Deserialize)]
struct Answer {
    user: User,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct User {
    /// Good for an hour.
    #[serde(default)]
    access_token: Option<String>,
    /// Good for as long as the account is there: what versions before 2.26 have instead.
    #[serde(default)]
    token: Option<String>,
}

impl User {
    fn key(self) -> Option<String> {
        self.access_token.or(self.token).filter(|key| plain(key))
    }
}

fn audiobookshelf(http: &dyn Http, found: &Found, name: &str, password: &str) -> Result<String> {
    let form = format!("username={}&password={}", url_encode(name), url_encode(password));
    let (text, cookie) = http.talk(&format!("{}/login", found.address), &form, "")?;
    let answer: Answer = serde_json::from_str(&text).map_err(|_| odd(&found.name))?;
    let renews = cookie.filter(|cookie| cookie.strip_prefix(RENEWS).is_some_and(plain));
    renews.or_else(|| answer.user.key()).ok_or_else(|| odd(&found.name))
}

/// A key that is good for now, and what the next one is asked for with.
fn renewed(http: &dyn Http, server: &Server) -> Result<(String, String)> {
    if !server.token.starts_with(RENEWS) {
        return Ok((server.token.clone(), server.token.clone()));
    }
    let asked = http.talk(&format!("{}/auth/refresh", server.address), "", &server.token);
    let (text, cookie) = asked.map_err(|e| shelf::told(e, &server.name, &server.address))?;
    let answer: Answer = serde_json::from_str(&text).map_err(|_| odd(&server.name))?;
    let next = cookie.filter(|cookie| cookie.strip_prefix(RENEWS).is_some_and(plain));
    let key = answer.user.key().ok_or_else(|| odd(&server.name))?;
    Ok((key, next.unwrap_or_else(|| server.token.clone())))
}

fn komga(http: &dyn Http, found: &Found, name: &str, password: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct Made {
        key: String,
    }
    // (Komga takes no two keys of one name. The person sees it in their list there.)
    let body = serde_json::json!({ "comment": format!("Crumpet {}", new_device_id()) }).to_string(); // (not shown)
    let url = format!("{}/api/v2/users/me/api-keys", found.address);
    let text = http.post_signed(&url, &basic(name, password), &body)?;
    let made: Made = serde_json::from_str(&text).map_err(|_| odd(&found.name))?;
    Some(made.key).filter(|key| plain(key)).ok_or_else(|| odd(&found.name))
}

fn kavita(http: &dyn Http, found: &Found, name: &str, password: &str) -> Result<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Account {
        #[serde(default)]
        api_key: Option<String>,
    }
    let body = serde_json::json!({ "username": name, "password": password, "apiKey": "" }).to_string();
    let text = http.submit_json(&format!("{}/api/Account/login", found.address), &body)?;
    let account: Account = serde_json::from_str(&text).map_err(|_| odd(&found.name))?;
    account.api_key.filter(|key| plain(key)).ok_or_else(|| {
        // (What it says when it refuses is JSON too, in some versions.)
        Error::Status { code: 401, url: found.address.clone() }
    })
}

/// The sign-ins kept, and those a newer Crumpet app wrote that this one does not understand:
/// they stay as they are. `None` where the keyring did not answer, which is not one with
/// nothing in it.
fn read(keeper: &Keeper) -> Option<(Vec<Server>, Vec<serde_json::Value>)> {
    let kept = keeper.look(BOOK_SERVERS)?;
    let kept: Vec<serde_json::Value> = kept.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let (mut known, mut others) = (Vec::new(), Vec::new());
    for one in kept {
        match Server::deserialize(&one) {
            Ok(server) => known.push(server),
            Err(_) => others.push(one),
        }
    }
    Some((known, others))
}

fn change(keeper: &Keeper, with: impl FnOnce(&mut Vec<Server>)) -> Result<()> {
    let _alone = KEEPING.lock().unwrap_or_else(|e| e.into_inner());
    let unanswered = || Error::Unsupported("The system's keyring did not answer.".into());
    let (mut all, others) = read(keeper).ok_or_else(unanswered)?;
    let before = all.clone();
    with(&mut all);
    if all == before {
        return Ok(());
    }
    if all.is_empty() && others.is_empty() {
        keeper.forget(BOOK_SERVERS);
        return Ok(());
    }
    let known = all.iter().map(serde_json::to_value).collect::<std::result::Result<Vec<_>, _>>()?;
    keeper.put(BOOK_SERVERS, &serde_json::to_string(&[known, others].concat())?)
}

/// The servers the person is signed in to. Asks the keyring, not the servers.
pub fn servers(keeper: &Keeper) -> Vec<Server> {
    known(keeper).unwrap_or_default()
}

/// The same, telling "signed in to none" from `None`, "the keyring did not answer": then a
/// client asks again later.
pub fn known(keeper: &Keeper) -> Option<Vec<Server>> {
    read(keeper).map(|(known, _)| known)
}

fn same(one: &Server, other: &Server) -> bool {
    (one.software, &one.address) == (other.software, &other.address)
}

/// One sign-in to each server: a new one takes the old one's place.
fn keep(keeper: &Keeper, server: &Server) -> Result<()> {
    change(keeper, |all| {
        all.retain(|other| !same(other, server));
        all.push(server.clone());
    })
}

/// Sign out: the sign-in and what was read there are forgotten on this device. Says whether
/// the server has ended it too: Audiobookshelf does, and Komga keeps the key it made in the
/// person's list of keys, where they can take it back.
pub fn sign_out(http: &dyn Http, keeper: &Keeper, shelves: &Path, server: &Server) -> Result<bool> {
    // (Not in the middle of a renewal, which has the newer key.)
    let alone = RENEWING.lock().unwrap_or_else(|e| e.into_inner());
    let known = servers(keeper).into_iter().find(|one| same(one, server)).unwrap_or_else(|| server.clone());
    let mut forgotten = Ok(());
    change(keeper, |all| {
        // (A list that cannot be deleted leaves the person signed in: they are told, and try
        // again.)
        forgotten = Shelf::forget(shelves, server);
        if forgotten.is_ok() {
            all.retain(|other| !same(other, server));
        }
    })?;
    drop(alone);
    forgotten?;
    if !known.token.starts_with(RENEWS) {
        return Ok(false);
    }
    Ok(http.talk(&format!("{}/logout", known.address), "", &known.token).is_ok())
}

fn signed_out(server: &Server) -> Error {
    Told::new(format!("You are signed out of {}.", server.name)).into()
}

/// Read what is on a server again and keep it. An error where the person signed out, or in
/// as somebody else, before it was read.
pub fn refresh(http: &dyn Http, keeper: &Keeper, shelves: &Path, server: &Server) -> Result<Shelf> {
    let alone = RENEWING.lock().unwrap_or_else(|e| e.into_inner());
    // (As it is kept now: another refresh may have renewed the key.)
    let Some(server) = servers(keeper).into_iter().find(|one| same(one, server)) else {
        return Err(signed_out(server));
    };
    let key = if server.software == Software::Audiobookshelf {
        let (key, next) = renewed(http, &server)?;
        // Kept before anything else can go wrong: the one before is good no longer.
        // (Unless somebody else signed in there meanwhile: this is not their key.)
        change(keeper, |all| {
            if let Some(kept) = all.iter_mut().find(|kept| **kept == server) {
                kept.token = next;
            }
        })?;
        key
    } else {
        server.token.clone()
    };
    drop(alone);
    let shelf = shelf::read(http, &server, &key)?;
    // Only for a sign-in that is still there: the person may have signed out meanwhile.
    let mut kept = Err(signed_out(&server));
    change(keeper, |all| {
        if all.iter().any(|one| same(one, &server) && one.who == server.who) {
            kept = shelf.keep(shelves);
        }
    })?;
    kept.map(|()| shelf)
}

/// What is known of each server from before, for a book's page to look in at once.
pub fn shelves(keeper: &Keeper, folder: &Path) -> Vec<Shelf> {
    servers(keeper).iter().filter_map(|server| Shelf::kept(folder, server)).collect()
}

#[cfg(test)]
mod tests;
