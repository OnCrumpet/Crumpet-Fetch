//! Signing in to a server of the person's own (Jellyfin, Emby, Plex), so that a title's
//! page can say first that they have it already (`crumpet_fetch::watch::shelf`).
//!
//! | | by a code, on any device | by name and password |
//! |---|---|---|
//! | Jellyfin | Quick Connect: the code is typed on the server's own page | yes |
//! | Emby | – | yes |
//! | Plex | on plex.tv/link | – |
//!
//! No password is kept: it goes to the server once, which answers with a key for this
//! device alone. The key is kept with the other sign-ins (`secrets::MEDIA_SERVERS`), and
//! the person can see and end it in the server's own list of devices.
//!
//! What the key can do there is what the person can: neither Jellyfin nor Emby gives out
//! smaller ones, and Plex's is one for all their servers. Crumpet reads what movies and
//! shows there are, and nothing else.
//!
//! * Jellyfin: `POST /QuickConnect/Initiate`, `GET /QuickConnect/Connect?secret=`,
//!   `POST /Users/AuthenticateWithQuickConnect`; Emby too: `POST /Users/AuthenticateByName`,
//!   and `POST /Sessions/Logout` to end it.
//! * Plex: `POST https://plex.tv/api/v2/pins`, `GET …/pins/{id}`, then
//!   `GET …/resources` for the servers and where each is.
//!
//! [Run against Jellyfin 12.4.0 and Emby 4.10.3 in containers on 2026-12-29: both ways in,
//! the list, and signing out. At Plex a code was asked for; nobody signed in with it, so
//! what follows is written from how Seerr reads it, and the list was read from a server of
//! Plex's that needs no sign-in.]

use crate::secrets::{Keeper, MEDIA_SERVERS};
use crate::sync::new_device_id;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::{is_local, url_encode, Http};
use crumpet_fetch::told::Told;
use crumpet_fetch::watch::shelf::{self, ask_plex, authorization, plex_address, Server, Shelf, Software};
use serde::Deserialize;
use std::path::Path;
use std::sync::Mutex;

const PLEX: &str = "https://plex.tv/api/v2";

/// Held while the list of servers is changed, and never while one is asked.
static KEEPING: Mutex<()> = Mutex::new(());

/// A server that answered at the address the person gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub software: Software,
    pub id: String,
    pub name: String,
    pub address: String,
    /// It hands out a code to type on another device.
    pub by_code: bool,
}

/// What to show, and what to ask with.
#[derive(Clone, PartialEq, Eq)]
pub struct Code {
    /// The short code the person types.
    pub user_code: String,
    /// Where they type it.
    pub page: String,
    /// The same with the code in it, for a phone to scan.
    pub page_with_code: String,
    pub interval: u64,
    pub expires_in: u64,
    device: String,
    asked: Asked,
}

#[derive(Clone, PartialEq, Eq)]
enum Asked {
    Jellyfin { server: Found, secret: String },
    Plex { id: u64 },
}

/// Where a sign-in stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poll {
    /// Not approved yet: ask again after the interval.
    Pending,
    /// Approved, and kept: the servers that are known now. (An account at Plex may have
    /// several.)
    Done(Vec<Server>),
    Expired,
}

/// The addresses to try for what the person typed: "192.168.1.10", "nas:8096",
/// "films.example.org/jellyfin". In the home, servers answer over http; elsewhere
/// only https is tried, whatever was typed.
fn addresses(typed: &str) -> Vec<String> {
    let typed = typed.trim();
    // (As a browser shows it, with the page that is open.)
    let typed = typed.split(['#', '?']).next().unwrap_or_default().trim_end_matches('/');
    let typed = typed.strip_suffix("/web/index.html").or(typed.strip_suffix("/web")).unwrap_or(typed);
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
        (true, false) => vec![format!("http://{typed}:8096"), format!("http://{typed}"), format!("https://{typed}")],
        (false, true) => vec![format!("https://{typed}")],
        (false, false) => vec![format!("https://{typed}"), format!("https://{typed}:8920")],
    }
}

/// What is at this address? For Jellyfin and Emby; Plex's servers are known to Plex.
pub fn look(http: &dyn Http, typed: &str) -> Result<Found> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Info {
        id: String,
        #[serde(default)]
        server_name: String,
        /// Only Jellyfin says.
        #[serde(default)]
        product_name: String,
    }
    let tried = addresses(typed);
    let mut plain = None;
    for address in &tried {
        let text = match http.get_private(&format!("{address}/System/Info/Public")) {
            Ok(text) => text,
            Err(e @ Error::PlainHttp { .. }) => {
                plain = Some(e);
                continue;
            }
            Err(_) => continue,
        };
        // (Many things answer at an address. Only one with a number of its own is a server.)
        let Ok(info) = serde_json::from_str::<Info>(&text) else { continue };
        if info.id.is_empty() || !info.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            continue;
        }
        let jellyfin = info.product_name.contains("Jellyfin"); // (not shown)
        let software = if jellyfin { Software::Jellyfin } else { Software::Emby };
        let quick =
            || http.get_private(&format!("{address}/QuickConnect/Enabled")).is_ok_and(|said| said.trim() == "true");
        let name = info.server_name.trim().to_string();
        return Ok(Found {
            software,
            id: info.id,
            name: if name.is_empty() { software.name().to_string() } else { name },
            address: address.clone(),
            by_code: jellyfin && quick(),
        });
    }
    if let Some(e) = plain {
        return Err(e);
    }
    Err(Told::new("No Jellyfin or Emby server answered there.")
        .detail("Type the address you open it with in a browser, such as 192.168.1.10:8096. This device has to be on the same network, unless your server can be reached from outside.")
        .into())
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SignedIn {
    access_token: String,
    user: User,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct User {
    id: String,
    #[serde(default)]
    name: String,
}

fn odd(name: &str) -> Error {
    Error::Parse(format!("{name}'s sign-in did not answer as it should."))
}

fn unreachable(name: &str, e: Error) -> Error {
    // (With no key in it: only what the person typed.)
    let keyless = |url: String| url.split('?').next().unwrap_or_default().to_string();
    match e {
        Error::Status { code, url } => Error::Status { code, url: keyless(url) },
        // (It answered: a code it no longer knows has run out, and is not waited for.)
        Error::NotFound(_) => Error::NotFound(format!("{name} no longer knows of this.")),
        Error::PlainHttp { url, host } => Error::PlainHttp { url: keyless(url), host },
        _ => Error::Network(format!("{name} could not be reached. Try again later.")),
    }
}

/// Ask a Jellyfin server for a code ([`Found::by_code`]).
pub fn start(http: &dyn Http, server: &Found) -> Result<Code> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Answer {
        secret: String,
        code: String,
    }
    let device = new_device_id();
    let signed = authorization(server.software, &device, "");
    let text = http.post_signed(&format!("{}/QuickConnect/Initiate", server.address), &signed, "");
    let answer: Answer =
        serde_json::from_str(&text.map_err(|e| unreachable(&server.name, e))?).map_err(|_| odd(&server.name))?;
    if !short(&answer.code) || answer.secret.is_empty() {
        return Err(odd(&server.name));
    }
    let page = format!("{}/web/#/quickconnect", server.address);
    Ok(Code {
        // (Its page takes no code from its address: a scanned one is still typed.)
        page_with_code: page.clone(),
        page,
        user_code: answer.code,
        interval: 5,
        // It drops them after ten minutes.
        expires_in: 10 * 60,
        device,
        asked: Asked::Jellyfin { server: server.clone(), secret: answer.secret },
    })
}

fn short(code: &str) -> bool {
    (1..=20).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Ask Plex for a code.
pub fn start_plex(http: &dyn Http) -> Result<Code> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Pin {
        id: u64,
        code: String,
        #[serde(default)]
        expires_in: u64,
    }
    let device = new_device_id();
    let url = plex_address(PLEX, "/pins?strong=false", &device);
    let text = http.post_form(&url, "").map_err(|e| unreachable("Plex", e))?;
    let pin: Pin = serde_json::from_str(&text).map_err(|_| odd("Plex"))?;
    if !short(&pin.code) || pin.id == 0 {
        return Err(odd("Plex"));
    }
    Ok(Code {
        page: "https://plex.tv/link".into(),
        page_with_code: format!("https://www.plex.tv/link/?pin={}", pin.code),
        user_code: pin.code,
        interval: 2,
        expires_in: pin.expires_in.clamp(60, 60 * 60),
        device,
        asked: Asked::Plex { id: pin.id },
    })
}

/// Ask whether the person has let this device in yet; the sign-in is kept once they have.
/// What did not get through is asked again.
pub fn poll(http: &dyn Http, keeper: &Keeper, code: &Code) -> Result<Poll> {
    let answer = match &code.asked {
        Asked::Jellyfin { server, secret } => poll_jellyfin(http, server, secret, &code.device),
        Asked::Plex { id } => poll_plex(http, *id, &code.device),
    };
    let servers = match answer {
        Ok(Some(servers)) => servers,
        Ok(None) => return Ok(Poll::Pending),
        Err(Error::NotFound(_) | Error::Status { code: 404, .. }) => return Ok(Poll::Expired),
        Err(e) if crate::passing(&e) => return Ok(Poll::Pending),
        Err(e) => return Err(e),
    };
    for server in &servers {
        keep_or_end(http, keeper, server)?;
    }
    Ok(Poll::Done(servers))
}

fn poll_jellyfin(http: &dyn Http, server: &Found, secret: &str, device: &str) -> Result<Option<Vec<Server>>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Asked {
        #[serde(default)]
        authenticated: bool,
    }
    let at = &server.address;
    let told = |e| unreachable(&server.name, e);
    let text = http.get_private(&format!("{at}/QuickConnect/Connect?secret={}", url_encode(secret))).map_err(told)?;
    let asked: Asked = serde_json::from_str(&text).map_err(|_| odd(&server.name))?;
    if !asked.authenticated {
        return Ok(None);
    }
    let signed = authorization(server.software, device, "");
    let body = serde_json::json!({ "Secret": secret }).to_string();
    let text = http.post_signed(&format!("{at}/Users/AuthenticateWithQuickConnect"), &signed, &body).map_err(told)?;
    Ok(Some(vec![signed_in(server, &text, device)?]))
}

/// Sign in with a name and a password (Jellyfin, Emby). The password is not kept.
pub fn with_password(http: &dyn Http, keeper: &Keeper, server: &Found, name: &str, password: &str) -> Result<Server> {
    let device = new_device_id();
    let signed = authorization(server.software, &device, "");
    let body = serde_json::json!({ "Username": name.trim(), "Pw": password }).to_string();
    let answer = http.post_signed(&format!("{}/Users/AuthenticateByName", server.address), &signed, &body);
    let text = answer.map_err(|e| match e {
        Error::Status { code: 400 | 401 | 403, .. } => {
            Told::new(format!("{} doesn't know this name and password.", server.name)).into()
        }
        e => unreachable(&server.name, e),
    })?;
    let server = signed_in(server, &text, &device)?;
    keep_or_end(http, keeper, &server)?;
    Ok(server)
}

fn signed_in(server: &Found, text: &str, device: &str) -> Result<Server> {
    let answer: SignedIn = serde_json::from_str(text).map_err(|_| odd(&server.name))?;
    let plain = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !plain(&answer.access_token) || !plain(&answer.user.id) {
        return Err(odd(&server.name));
    }
    Ok(Server {
        software: server.software,
        id: server.id.clone(),
        name: server.name.clone(),
        address: server.address.clone(),
        user: answer.user.id,
        who: answer.user.name,
        token: answer.access_token,
        device: device.to_string(),
    })
}

fn poll_plex(http: &dyn Http, id: u64, device: &str) -> Result<Option<Vec<Server>>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Pin {
        #[serde(default)]
        auth_token: Option<String>,
    }
    #[derive(Deserialize)]
    struct Account {
        id: u64,
        #[serde(default)]
        username: String,
        #[serde(default)]
        title: String,
    }
    let get = |path: &str, token: &str| ask_plex(http, PLEX, path, device, token);
    let told = |e| unreachable("Plex", e);
    let pin: Pin = serde_json::from_str(&get(&format!("/pins/{id}"), "").map_err(told)?).map_err(|_| odd("Plex"))?;
    let Some(token) = pin.auth_token.filter(|token| !token.is_empty()) else { return Ok(None) };
    let account: Account = serde_json::from_str(&get("/user", &token).map_err(told)?).map_err(|_| odd("Plex"))?;
    let who = if account.title.is_empty() { account.username } else { account.title };
    let servers = plex_servers(http, device, &token)?;
    if servers.is_empty() {
        return Err(Told::new("There is no Plex server in this account.").into());
    }
    let mut reached = Vec::new();
    for resource in &servers {
        // (One that is off now is not lost: it is kept with the address Plex names first.)
        let Some(address) = resource.answers(http).or_else(|| resource.first()) else { continue };
        // (The account's own key opens all of the person's servers, and is for no one else's:
        // a friend's comes with a key of its own.)
        let own = resource.owned.then(|| token.clone());
        let Some(token) = resource.access_token.clone().filter(|key| !key.is_empty()).or(own) else { continue };
        reached.push(Server {
            software: Software::Plex,
            id: resource.client_identifier.clone(),
            name: resource.name.clone(),
            address,
            user: account.id.to_string(),
            who: who.clone(),
            token,
            device: device.to_string(),
        });
    }
    // (Nothing would be kept, which is not being signed in.)
    if reached.is_empty() {
        return Err(Told::new("Plex gives no address for your server. Turn the server on, then sign in again.").into());
    }
    Ok(Some(reached))
}

/// Something in a Plex account: a server, or an app.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resource {
    #[serde(default)]
    name: String,
    client_identifier: String,
    #[serde(default)]
    provides: String,
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    owned: bool,
    #[serde(default)]
    connections: Vec<Connection>,
}

#[derive(Deserialize)]
struct Connection {
    uri: String,
    #[serde(default)]
    local: bool,
    #[serde(default)]
    relay: bool,
}

fn plex_servers(http: &dyn Http, device: &str, token: &str) -> Result<Vec<Resource>> {
    let text = ask_plex(http, PLEX, "/resources?includeHttps=1&includeRelay=0", device, token);
    let text = text.map_err(|e| unreachable("Plex", e))?;
    let all: Vec<serde_json::Value> = serde_json::from_str(&text).map_err(|_| odd("Plex"))?;
    let all = all.into_iter().filter_map(|one| serde_json::from_value::<Resource>(one).ok());
    let plain = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    Ok(all
        .filter(|one| one.provides.split(',').any(|what| what == "server") && plain(&one.client_identifier)) // (not shown)
        .collect())
}

impl Resource {
    /// In the home first. Only over https, which Plex gives every server a name for, or in
    /// the home itself.
    fn addresses(&self) -> Vec<String> {
        let mut all: Vec<&Connection> = self.connections.iter().filter(|one| !one.relay).collect();
        all.sort_by_key(|one| !one.local);
        let safe = |uri: &&str| uri.starts_with("https://") || is_local(uri);
        all.iter().map(|one| one.uri.trim_end_matches('/')).filter(safe).map(str::to_string).collect()
    }

    fn first(&self) -> Option<String> {
        self.addresses().into_iter().next()
    }

    /// The first address the server itself answers at. Asked without the key: another
    /// machine may have the address now.
    fn answers(&self, http: &dyn Http) -> Option<String> {
        self.addresses().into_iter().find(|address| is_at(http, Software::Plex, &self.client_identifier, address))
    }
}

/// Does this server answer at this address? Asked without the key: on another network, or
/// another day, it may be another machine's address, which is not to be shown it.
fn is_at(http: &dyn Http, software: Software, id: &str, address: &str) -> bool {
    let (said, at) = match software {
        Software::Plex => {
            (http.get_signed(&format!("{address}/identity"), "Crumpet"), "/MediaContainer/machineIdentifier")
        } // (not shown)
        _ => (http.get_private(&format!("{address}/System/Info/Public")), "/Id"), // (not shown)
    };
    let said = said.ok().and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    said.as_ref().and_then(|said| said.pointer(at)?.as_str()) == Some(id)
}

/// The sign-ins that are kept.
#[derive(Default)]
struct Kept {
    servers: Vec<Server>,
    /// What else is among them that this version cannot read (a newer one's), which stays
    /// as it is.
    others: Vec<serde_json::Value>,
    /// These are all there are: a list was there, and all of it was read.
    whole: bool,
}

fn read(keeper: &Keeper) -> Result<Kept> {
    // (A keyring that does not answer is not one with nothing in it.)
    let kept = keeper.look(MEDIA_SERVERS);
    let kept = kept.ok_or_else(|| Error::Unsupported("The system's keyring did not answer.".into()))?;
    let all: Vec<serde_json::Value> = match kept.map(|text| serde_json::from_str(&text)) {
        Some(Ok(serde_json::Value::Array(all))) => all,
        // (Some later version's way to write them. Written over, they would be lost to it.)
        Some(Ok(_)) => {
            return Err(Error::Unsupported("Your sign-ins to media servers were saved by a newer version.".into()))
        }
        // (Nothing there, or nothing that anybody could read.)
        Some(Err(_)) | None => return Ok(Kept::default()),
    };
    let mut kept = Kept { whole: true, ..Kept::default() };
    for one in all {
        match Server::deserialize(&one) {
            Ok(server) => kept.servers.push(server),
            Err(_) => {
                kept.others.push(one);
                kept.whole = false;
            }
        }
    }
    Ok(kept)
}

fn change(keeper: &Keeper, with: impl FnOnce(&mut Vec<Server>)) -> Result<()> {
    let _alone = KEEPING.lock().unwrap_or_else(|e| e.into_inner());
    let Kept { servers: mut all, mut others, .. } = read(keeper)?;
    let before = all.clone();
    with(&mut all);
    if all == before {
        return Ok(());
    }
    // (An empty list is written too: it says that the person is signed in nowhere, which
    // nothing being there does not. See `shelves`.)
    let written: std::result::Result<Vec<_>, _> = all.iter().map(serde_json::to_value).collect();
    others.splice(0..0, written?);
    keeper.put(MEDIA_SERVERS, &serde_json::to_string(&others)?)
}

/// The servers the person is signed in to. Asks the keyring, not the servers.
pub fn servers(keeper: &Keeper) -> Vec<Server> {
    read(keeper).unwrap_or_default().servers
}

/// Keep a sign-in that was just made; where that fails, end it at the server too, or a key
/// nobody has would go on working there.
fn keep_or_end(http: &dyn Http, keeper: &Keeper, server: &Server) -> Result<()> {
    keep(keeper, server).inspect_err(|_| {
        end(http, server);
    })
}

/// Ask a server to end a sign-in. Says whether it did. (Plex has no such question.)
fn end(http: &dyn Http, server: &Server) -> bool {
    if server.software == Software::Plex || !is_at(http, server.software, &server.id, &server.address) {
        return false;
    }
    let signed = authorization(server.software, &server.device, &server.token);
    http.post_signed(&format!("{}/Sessions/Logout", server.address), &signed, "").is_ok()
}

/// One sign-in to each server: a new one takes the old one's place.
fn keep(keeper: &Keeper, server: &Server) -> Result<()> {
    let same = |other: &Server| other.software == server.software && other.id == server.id;
    change(keeper, |all| {
        all.retain(|other| !same(other));
        all.push(server.clone());
    })
}

/// Sign out: the sign-in and what was read there are forgotten on this device, and the
/// server is asked to end it. Says whether it did: one that is off, and Plex, still have
/// this device in their list, where the person can take it out.
pub fn sign_out(http: &dyn Http, keeper: &Keeper, shelves: &Path, server: &Server) -> Result<bool> {
    change(keeper, |all| all.retain(|other| (other.software, &other.id) != (server.software, &server.id)))?;
    // (Both are done whatever comes of the other: the sign-in is gone from here, and there is
    // nothing left to press again.)
    let forgotten = Shelf::forget(shelves, server);
    let ended = end(http, server);
    forgotten.map(|_| ended)
}

/// Read what is on a server again and keep it. Of a Plex server that does not answer where
/// it was, Plex is asked where it is now.
pub fn refresh(http: &dyn Http, keeper: &Keeper, shelves: &Path, server: &Server) -> Result<Shelf> {
    let mut server = server.clone();
    if !is_at(http, server.software, &server.id, &server.address) {
        let moved = match server.software {
            Software::Plex => {
                let known = plex_servers(http, &server.device, &server.token).unwrap_or_default();
                known.iter().find(|one| one.client_identifier == server.id).and_then(|one| one.answers(http))
            }
            _ => None,
        };
        let gone = || format!("{} could not be reached. It may be off, or on another network.", server.name);
        server.address = moved.ok_or_else(|| Error::Network(gone()))?;
    }
    let shelf = shelf::read(http, &server)?;
    // Only for a sign-in that is still there: the person may have signed out meanwhile. (The
    // list is written before anybody else has a turn, or signing out just then would leave it.)
    let mut written = Ok(());
    change(keeper, |all| {
        if let Some(kept) = all.iter_mut().find(|kept| kept.token == server.token && kept.id == server.id) {
            kept.address = server.address.clone();
            written = shelf.keep(shelves);
        }
    })?;
    written?;
    Ok(shelf)
}

/// What is known of each server from before, for a title's page to look in at once.
pub fn shelves(keeper: &Keeper, folder: &Path) -> Vec<Shelf> {
    // (Of a keyring that does not answer it is not known what is to go; nor of the file that
    // stands in for it, in which there may be nothing yet.)
    let kept = read(keeper).unwrap_or_default();
    if kept.whole {
        Shelf::only(folder, &kept.servers);
    }
    kept.servers.iter().filter_map(|server| Shelf::kept(folder, server)).collect()
}

#[cfg(test)]
mod tests;
