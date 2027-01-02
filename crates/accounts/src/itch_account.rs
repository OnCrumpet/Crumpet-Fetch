//! An itch.io account the person signed in to: the sign-in itself, what the account owns,
//! and the files of a game.
//!
//! itch.io documents all of this for other apps (<https://itch.io/docs/api/oauth> and
//! <https://itch.io/docs/api/serverside>). The person signs in on itch.io's own page, in
//! their own browser, and says there what this app may do: see who they are, see what they
//! own, and download the files of what they own and of what costs nothing ([`SCOPES`]). No
//! password is seen here, and there is no secret in the app: itch.io has every app show
//! instead that whoever hands in the one-time code is whoever asked for it (PKCE).
//!
//! Two ways lead there:
//!
//! - [`InBrowser`]: this device's browser, which itch.io sends back to this device.
//! - [`OnPhone`]: for a TV. A phone opens a page the TV serves on the home network, follows
//!   its link to itch.io, is shown a code there and puts it into that page. itch.io's own
//!   sign-in by a scanned code is only for apps itch.io has let in, which this one is not.
//!
//! The key that comes of it does not run out. [`sign_out`] has itch.io forget it.
//!
//! **Not available yet:** itch.io knows an app by a number it gives it, and there is none for
//! this one ([`CLIENT_ID`]). [`client`] is `None` until there is.
//!
//! [Written from itch.io's documentation as it stood on 2026-12-27 and from its own open
//! library, go-itchio (MIT). Every answer was a stand-in: nobody has signed in with it.]

use crate::handoff::{self, Handoff, Link, Page};
use crumpet_fetch::account::itch::{API, AUTHORIZE_URL};
use crumpet_fetch::account::{ItchAccount, ItchDownload, ItchFiles, ItchGame, ItchSystems, ItchUpload};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::{naming_its_host_only, url_encode, Http};
use crumpet_fetch::source::itch::key_of;
use crumpet_fetch::told::{Account, Action, Told};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// What itch.io calls this app. Not a secret: it is in the address the browser opens. Empty
/// until the app is registered there (itch.io/user/settings/oauth-apps), with `REDIRECT`
/// and [`OUT_OF_BAND`] as the places a sign-in may end.
pub const CLIENT_ID: &str = "";

/// Another app's number, for a trial before there is one of its own.
pub const CLIENT_ID_VARIABLE: &str = "CRUMPET_ITCH_CLIENT_ID"; // (not shown)

/// What this app asks to be allowed, and no more.
pub const SCOPES: &str = "profile:me profile:owned game:view:uploads"; // (not shown)

/// Where itch.io sends this device's browser back to. (The port is free: itch.io lets it
/// differ from the one that was registered.)
const PATH: &str = "/itch"; // (not shown)

/// What itch.io is told where no browser of this device's comes back: it shows the code.
pub const OUT_OF_BAND: &str = "urn:ietf:wg:oauth:2.0:oob"; // (not shown)

/// How long a sign-in in the browser is waited for.
const OPEN_FOR: Duration = Duration::from_secs(15 * 60);

/// Pages of what the account owns asked for at most, of [`A_PAGE`] each.
const PAGES: u32 = 100;
const A_PAGE: u32 = 200;

/// What itch.io calls this app; `None` where signing in is not available, and is not to be
/// offered.
pub fn client() -> Option<String> {
    client_of(CLIENT_ID, std::env::var(CLIENT_ID_VARIABLE).ok())
}

fn client_of(own: &str, trial: Option<String>) -> Option<String> {
    let id = trial.filter(|id| !id.is_empty()).unwrap_or_else(|| own.to_string());
    let plain = id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    ((1..=100).contains(&id.len()) && plain).then_some(id)
}

/// One sign-in: what makes its code good for nobody else.
struct Asking {
    client: String,
    verifier: String,
    state: String,
    back: String,
}

impl Asking {
    fn new(client: &str, back: String) -> std::io::Result<Asking> {
        let random = || {
            let mut bytes = [0u8; 32];
            getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
            Ok::<_, std::io::Error>(crumpet_fetch::http::hex(&bytes))
        };
        Ok(Asking { client: client.to_string(), verifier: random()?, state: random()?, back })
    }

    /// Where the person signs in.
    fn address(&self) -> String {
        let challenge = crumpet_fetch::b64::encode(&Sha256::digest(self.verifier.as_bytes()));
        let challenge = challenge.trim_end_matches('=').replace('+', "-").replace('/', "_");
        format!(
            "{AUTHORIZE_URL}?client_id={}&scope={}&response_type=code&redirect_uri={}&state={}&code_challenge={challenge}&code_challenge_method=S256", // (not shown)
            url_encode(&self.client),
            url_encode(SCOPES),
            url_encode(&self.back),
            self.state,
        )
    }

    /// The key for the account, for the one-time code.
    fn key(&self, http: &dyn Http, code: &str) -> Result<String> {
        let form = format!(
            "grant_type=authorization_code&code={}&code_verifier={}&redirect_uri={}&client_id={}", // (not shown)
            url_encode(code),
            self.verifier,
            url_encode(&self.back),
            url_encode(&self.client),
        );
        let answer = http.ask_form(&format!("{API}/oauth/token"), &form)?; // (not shown)
        let said: Value = serde_json::from_str(&answer).map_err(|_| unreadable())?;
        match said["access_token"].as_str().filter(|key| key_ok(key)) {
            Some(key) => Ok(key.to_string()),
            None => {
                let why = said["error"].as_str().unwrap_or("no key in the answer").chars().take(80).collect::<String>(); // (not shown)
                Err(Told::new("itch.io didn't take that code.")
                    .detail(format!("A code works once, and for ten minutes. Start the sign-in again. ({why})"))
                    .action(Action::SignIn(Account::Itch))
                    .into())
            }
        }
    }
}

/// Could this be a key? It goes into a request's header, where a line break would begin
/// another.
fn key_ok(key: &str) -> bool {
    (8..=1000).contains(&key.len()) && key.chars().all(|c| c.is_ascii_graphic())
}

/// Could this be a one-time code? What one looks like is not documented.
fn code_ok(code: &str) -> bool {
    (4..=1000).contains(&code.len()) && code.chars().all(|c| c.is_ascii_graphic())
}

fn unreadable() -> Error {
    Error::Parse("itch.io's answer could not be read.".into())
}

/// A sign-in in this device's own browser, waited for; dropping it stops the waiting.
pub struct InBrowser {
    asking: Asking,
    stop: Arc<AtomicBool>,
    ran_out: Arc<AtomicBool>,
    came: mpsc::Receiver<Came>,
}

/// What a browser came back with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Came {
    /// The one-time code, for [`InBrowser::key`].
    Code(String),
    /// The person said no on itch.io's page, or itch.io did.
    Refused,
}

impl InBrowser {
    /// Begin to wait. `done` and `refused` are what the browser is told at the end ("Signed in.
    /// You can close this page.", "Not signed in."), in the person's language.
    pub fn start(client: &str, done: &str, refused: &str) -> std::io::Result<InBrowser> {
        InBrowser::start_for(OPEN_FOR, client, done, refused)
    }

    fn start_for(open_for: Duration, client: &str, done: &str, refused: &str) -> std::io::Result<InBrowser> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let asking = Asking::new(client, format!("http://127.0.0.1:{port}{PATH}"))?; // (not shown)
        let stop = Arc::new(AtomicBool::new(false));
        let (tell, came) = mpsc::channel();
        let (stopped, state) = (stop.clone(), asking.state.clone());
        let (done, refused) = (done.to_string(), refused.to_string());
        let ran_out = Arc::new(AtomicBool::new(false));
        let over = ran_out.clone();
        std::thread::spawn(move || {
            let until = Instant::now() + open_for;
            while !stopped.load(Ordering::SeqCst) && Instant::now() < until {
                let Ok((stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                if let Some(what) = come_back(stream, &state, &done, &refused) {
                    let _ = tell.send(what);
                    return;
                }
            }
            over.store(!stopped.load(Ordering::SeqCst), Ordering::SeqCst);
        });
        Ok(InBrowser { asking, stop, ran_out, came })
    }

    /// The page to open in the browser.
    pub fn address(&self) -> String {
        self.asking.address()
    }

    /// What the browser came back with, once it has.
    pub fn take(&self) -> Option<Came> {
        self.came.try_recv().ok()
    }

    /// Has the waiting ended because its time was over? The sign-in is then to be started anew.
    pub fn ran_out(&self) -> bool {
        self.ran_out.load(Ordering::SeqCst)
    }

    /// The key for the account, to be kept as `secrets::ITCH`. Asks itch.io: call it off the
    /// interface's thread.
    pub fn key(&self, http: &dyn Http, code: &str) -> Result<String> {
        self.asking.key(http, code)
    }
}

impl Drop for InBrowser {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// One request to this device's own address: the browser coming back, or anything else (it
/// asks for a picture for its tab, and any page can make it ask for more), which is turned
/// away. Only what carries `state` is the answer to what was asked.
fn come_back(stream: TcpStream, state: &str, done: &str, refused: &str) -> Option<Came> {
    stream.set_nonblocking(false).ok()?;
    let mut out = stream.try_clone().ok()?;
    let mut reader = BufReader::new(handoff::Hurried::new(stream).take(16 * 1024));
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    // (The rest is read too: a browser takes an answer that comes too early for a fault.)
    let mut header = String::new();
    while reader.read_line(&mut header).ok()? > 0 && !header.trim().is_empty() {
        header.clear();
    }
    let came = answer_in(&line, state);
    let (status, words) = match &came {
        Some(Came::Code(_)) => ("200 OK", done),    // (not shown)
        Some(Came::Refused) => ("200 OK", refused), // (not shown)
        None => ("404 Not Found", ""),              // (not shown)
    };
    let _ = handoff::reply(&mut out, status, &handoff::said(&Page::default(), words));
    came
}

/// What the first line of a request says: `GET /itch?code=…&state=… HTTP/1.1`.
fn answer_in(line: &str, state: &str) -> Option<Came> {
    let asked = line.strip_prefix("GET ")?.split_whitespace().next()?;
    let query = asked.strip_prefix(PATH)?.strip_prefix('?')?;
    if handoff::field(query, "state").as_deref() != Some(state) {
        return None;
    }
    match handoff::field(query, "code").filter(|code| code_ok(code)) {
        Some(code) => Some(Came::Code(code)),
        None => handoff::field(query, "error").map(|_| Came::Refused),
    }
}

/// The words of the page a phone opens, in the person's language.
#[derive(Debug, Clone)]
pub struct PhoneWords {
    /// "Sign in to itch.io, copy the code it shows, and paste it here."
    pub what: String,
    /// The link to itch.io: "Open itch.io".
    pub link: String,
    /// The button: "Send to the TV".
    pub send: String,
    /// "Sent. Look at your TV."
    pub done: String,
    /// Said above the box where something else was sent: "That is not the code. Copy the one
    /// itch.io shows, and paste it here."
    pub not_it: String,
}

/// A sign-in on a phone, waited for by a TV; dropping it stops the waiting.
///
/// The phone's page is plain http on the home network. What goes over it is itch.io's address
/// and the one-time code, which is worth nothing without the number this device made up and
/// keeps to itself. Whoever reads along on the network could send a code of their *own*
/// account first: so show the account's name once signed in.
pub struct OnPhone {
    asking: Asking,
    page: Handoff,
}

impl OnPhone {
    /// Begin to wait, at this device's address on its network.
    pub fn start(client: &str, words: PhoneWords) -> std::io::Result<OnPhone> {
        let ip = handoff::own_address().ok_or_else(|| std::io::Error::other("no network"))?; // (not shown)
        OnPhone::start_on(ip, client, words)
    }

    /// The same, at this one address of the device's.
    pub fn start_on(ip: IpAddr, client: &str, words: PhoneWords) -> std::io::Result<OnPhone> {
        OnPhone::start_for(handoff::OPEN_FOR, ip, client, words)
    }

    fn start_for(open_for: Duration, ip: IpAddr, client: &str, words: PhoneWords) -> std::io::Result<OnPhone> {
        let asking = Asking::new(client, OUT_OF_BAND.to_string())?;
        let fits = |sent: &str| typed_code(sent).is_some();
        let link = Link { address: asking.address(), label: words.link, fits, not_it: words.not_it };
        let page = Page { what: words.what, send: words.send, done: words.done, ..Page::default() };
        Ok(OnPhone { asking, page: handoff::start_with_link_for(ip, page, link, open_for)? })
    }

    /// What to draw as a code to scan, and to write beside it.
    pub fn address(&self) -> &str {
        self.page.url()
    }

    /// itch.io's own page, for a client that shows it and has the code typed on the device.
    pub fn sign_in_address(&self) -> String {
        self.asking.address()
    }

    /// Has the page stopped answering because its time was over? The sign-in is then to be
    /// started anew.
    pub fn ran_out(&self) -> bool {
        self.page.ran_out()
    }

    /// The code, once one was sent. What cannot be one never gets here: the phone is told, and
    /// the right one can still be sent.
    pub fn take(&self) -> Option<String> {
        std::iter::from_fn(|| self.page.take()).find_map(|sent| typed_code(&sent))
    }

    /// The key for the account, to be kept as `secrets::ITCH`. Asks itch.io: call it off the
    /// interface's thread.
    pub fn key(&self, http: &dyn Http, code: &str) -> Result<String> {
        self.asking.key(http, code)
    }
}

/// The code in what somebody pasted or typed.
pub fn typed_code(text: &str) -> Option<String> {
    let mut words = text.split_whitespace();
    words.next().filter(|code| code_ok(code) && words.next().is_none()).map(str::to_string)
}

/// Have itch.io forget the key. The person is signed out here whatever comes of it.
pub fn sign_out(http: &dyn Http, client: &str, key: &str) -> Result<()> {
    let form = format!("token={}&client_id={}", url_encode(key), url_encode(client)); // (not shown)
    http.post_form(&format!("{API}/oauth/revoke"), &form).map(|_| ()) // (not shown)
}

/// The sign-in is not good any more, or there is none.
pub fn sign_in_first() -> Error {
    Told::new("Sign in to itch.io first.").action(Action::SignIn(Account::Itch)).into()
}

/// Ask itch.io something as the account.
fn ask(http: &dyn Http, key: &str, address: &str) -> Result<Value> {
    if !key_ok(key) {
        return Err(sign_in_first());
    }
    // (An address may have the number of what the person bought in it.)
    let address = format!("{API}{address}");
    let answer = http.get_signed(&address, &format!("Bearer {key}")).map_err(|e| match e {
        Error::Status { code: 401, .. } => sign_in_first(),
        other => naming_its_host_only(other, &address),
    })?;
    let said: Value = serde_json::from_str(&answer).map_err(|_| unreadable())?;
    // (itch.io says some of its refusals in an answer like any other.)
    if let Some(errors) = said["errors"].as_array().filter(|errors| !errors.is_empty()) {
        let words: Vec<&str> = errors.iter().filter_map(Value::as_str).collect();
        let words: String = words.join(", ").chars().take(200).collect();
        return Err(match words.contains("invalid key") || words.contains("invalid_token") {
            true => sign_in_first(),
            false => Told::new("itch.io couldn't answer that.").detail(format!("itch.io says: {words}")).into(),
        });
    }
    Ok(said)
}

/// The name the account shows.
pub fn name(http: &dyn Http, key: &str) -> Result<String> {
    let said = ask(http, key, "/profile")?; // (not shown)
    let user = &said["user"];
    let shown = text(&user["display_name"], 80);
    Ok(if shown.is_empty() { text(&user["username"], 80) } else { shown })
}

/// Who it is and everything the account owns, page after page, for as long as `going` says
/// to. An error where any page is missing: half a list would look like games taken away.
pub fn account(http: &dyn Http, key: &str, going: &dyn Fn() -> bool) -> Result<ItchAccount> {
    let name = name(http, key)?;
    let mut owned: Vec<ItchGame> = Vec::new();
    for page in 1..=PAGES {
        if !going() {
            return Err(Error::Cancelled);
        }
        let said = ask(http, key, &format!("/profile/owned-keys?page={page}&per_page={A_PAGE}"))?; // (not shown)
                                                                                                   // (A list that is empty is written `{}`.)
        let keys = said["owned_keys"].as_array().cloned().unwrap_or_default();
        if keys.is_empty() {
            break;
        }
        owned.extend(keys.iter().filter_map(game));
    }
    owned.sort_by(|a, b| (&a.key, a.download_key).cmp(&(&b.key, b.download_key)));
    // (Bought and in a bundle too: two keys, one game.)
    owned.dedup_by(|a, b| a.key == b.key);
    Ok(ItchAccount { name, owned })
}

/// One of the account's keys, and the game it is for. `None` for what has no page that could
/// be opened (a maker can take a game down).
fn game(owned: &Value) -> Option<ItchGame> {
    let game = &owned["game"];
    let cover = text(&game["cover_url"], 500);
    let found = ItchGame {
        key: key_of(game["url"].as_str()?)?,
        id: game["id"].as_u64().filter(|id| *id > 0)?,
        download_key: owned["id"].as_u64().filter(|id| *id > 0)?,
        title: text(&game["title"], 200),
        about: text(&game["short_text"], 1000),
        maker: [&game["user"]["display_name"], &game["user"]["username"]]
            .into_iter()
            .map(|name| text(name, 120))
            .find(|name| !name.is_empty())
            .unwrap_or_default(),
        cover: if cover.starts_with("https://") { cover } else { String::new() },
        kind: text(&game["classification"], 40),
        released: day(&game["published_at"]),
        systems: systems(game),
    };
    (!found.title.is_empty()).then_some(found)
}

fn text(value: &Value, longest: usize) -> String {
    let said = value.as_str().unwrap_or_default().trim();
    said.chars().filter(|c| !c.is_control()).take(longest).collect()
}

/// The day in `2019-03-04T05:06:07Z`, or nothing.
fn day(value: &Value) -> String {
    let day: String = value.as_str().unwrap_or_default().chars().take(10).collect();
    match crumpet_fetch::model::days_since(&day, crumpet_fetch::library::now_unix()) {
        Some(_) => day,
        None => String::new(),
    }
}

/// The systems a maker ticked: a list of marks (`p_windows`), or one word to each.
fn systems(of: &Value) -> ItchSystems {
    let marks = of["traits"].as_array();
    let has = |mark: &str, name: &str| {
        marks.is_some_and(|marks| marks.iter().any(|said| said.as_str() == Some(mark)))
            || matches!(&of["platforms"][name], Value::String(said) if !said.is_empty())
            || of["platforms"][name] == Value::Bool(true)
    };
    ItchSystems {
        windows: has("p_windows", "windows"), // (not shown)
        mac: has("p_osx", "osx"),             // (not shown)
        linux: has("p_linux", "linux"),       // (not shown)
        android: has("p_android", "android"), // (not shown)
    }
}

/// The files of games, asked for as the account whose key this is.
pub struct Files {
    http: Arc<dyn Http>,
    key: String,
}

impl Files {
    pub fn new(http: Arc<dyn Http>, key: String) -> Files {
        Files { http, key }
    }
}

impl ItchFiles for Files {
    fn files(&self, game: u64, download_key: Option<u64>) -> Result<Vec<ItchUpload>> {
        let by = download_key.map_or(String::new(), |by| format!("?download_key_id={by}")); // (not shown)
        let said = ask(&*self.http, &self.key, &format!("/games/{game}/uploads{by}"))?; // (not shown)
        let files = said["uploads"].as_array().cloned().unwrap_or_default();
        Ok(files.iter().filter_map(upload).collect())
    }
}

/// One file of a game. `None` for what is not the game (its music, a manual), what is only
/// promised (a game sold before it is out), and what lies at another site itch.io only links
/// to: nothing is known of that one, neither its size nor whether it is a file at all.
fn upload(said: &Value) -> Option<ItchUpload> {
    let kind = said["type"].as_str().unwrap_or("default"); // (not shown)
    let elsewhere = said["storage"].as_str() == Some("external"); // (not shown)
    if elsewhere || kind != "default" || said["preorder"] == Value::Bool(true) {
        return None;
    }
    let build = &said["build"];
    let published = [&build["created_at"], &said["created_at"]].into_iter().map(day).find(|day| !day.is_empty());
    let published = published.unwrap_or_default();
    // (With the day, by which an update is told: see `version::offers_newer`.)
    let called = match (text(&build["user_version"], 60), build["version"].as_u64()) {
        (own, _) if !own.is_empty() => own,
        (_, Some(number)) => format!("build {number}"),
        _ => String::new(),
    };
    let version = crumpet_fetch::version::of_upload(&called, &published);
    let found = ItchUpload {
        id: said["id"].as_u64().filter(|id| *id > 0)?,
        file: text(&said["filename"], 200),
        size: said["size"].as_u64().unwrap_or(0),
        systems: systems(said),
        demo: said["demo"] == Value::Bool(true),
        version,
        published,
    };
    (!found.file.is_empty()).then_some(found)
}

/// Lent to an install, which is given the file to fetch and little else (as
/// `amazon_account::lend` does).
static LENT: Mutex<Option<String>> = Mutex::new(None);

pub fn lend(key: String) {
    *LENT.lock().unwrap() = Some(key);
}

pub fn take_back() {
    *LENT.lock().unwrap() = None;
}

pub fn lent() -> Option<String> {
    LENT.lock().unwrap().clone()
}

/// Where a file can be fetched from now. Only itch.io itself is shown the key: the address
/// it answers with is good for a short while without one, for anybody who has it.
pub fn file_address(http: &dyn Http, key: &str, file: &ItchDownload) -> Result<String> {
    if !key_ok(key) {
        return Err(sign_in_first());
    }
    let by = if file.download_key > 0 { format!("?download_key_id={}", file.download_key) } else { String::new() }; // (not shown)
    let address = format!("{API}/uploads/{}/download{by}", file.upload); // (not shown)
    let leads = http.signed_leads_to(&address, &format!("Bearer {key}")).map_err(|e| match e {
        Error::Status { code: 401, .. } => sign_in_first(),
        Error::Status { code: 400 | 403 | 404, .. } => Told::new("itch.io doesn't give this file to your account.")
            .detail("The game may have to be bought first, or its maker took the file down. Its page on itch.io says which.")
            .into(),
        other => naming_its_host_only(other, &address),
    })?;
    let fine = leads.starts_with("https://") && leads.len() <= 4000 && !leads.chars().any(char::is_whitespace);
    fine.then_some(leads).ok_or_else(unreadable)
}

#[cfg(test)]
mod tests;
