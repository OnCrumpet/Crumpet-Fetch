//! A small browser window for signing in to another store on its own page.
//!
//! Steam will tell a signed-in browser which games the account owns, and nobody
//! else without a key that has to be kept secret. So the store shows Steam's own
//! sign-in page in a window, and once the person has signed in there it asks Steam,
//! as that browser, for the list. The password is typed into Steam's page and never
//! passes through this program; what comes back is the account's number and the ids
//! of what it owns, printed as one line for the store to read.
//!
//! Then, unseen, it opens the account's own Games page on Steam's community site,
//! which carries how long each game was played in the page itself, and hands those
//! numbers on with the list. No key is asked for or read.
//!
//! \[Seen signed in on 2026-12-06, with the maintainer's account: the store's pages
//! no longer carry a key for Steam's interface (`data-store_user_config` holds no
//! `webapi_token`), so asking with one is not done. The Games page is built by
//! Steam's own scripts; `window.SSR.renderContext.queryData` held 904 games with
//! `appid`, `playtime_forever` and `rtime_last_played`. The first visit to the
//! community site after signing in passes through its sign-in page, which sends the
//! window back signed in by itself in a second or two: Steam's sign-in on the store
//! cannot set the community site's cookie in WebKit, which keeps a site from setting
//! another's. The Games page is shown only to someone signed in: asked without, Steam
//! sends the browser to its sign-in page. Not tried: the first visit straight after a
//! fresh sign-in (the window seen had visited the community site already), and
//! macOS and Windows.\]
//!
//! The window is deliberately not a browser: it goes to Steam's addresses and
//! nowhere else, opens no other windows, and shows which site it is on in its title.

use std::path::Path;

pub mod apikey;
pub mod post;

/// Where the window starts. Signed in already, Steam sends it on to the store's
/// front page, which is where the list is asked for.
pub const STEAM_START: &str = "https://store.steampowered.com/login/?redir=&redir_ssl=1";

/// The store's front page: where a window nobody sees starts, to ask again as
/// whoever signed in before.
pub const STEAM_FRONT: &str = "https://store.steampowered.com/";

/// The one page whose word is taken for who is signed in.
pub const STEAM_STORE_HOST: &str = "store.steampowered.com";

/// Run in Steam's pages. On the store's own pages, once Steam says someone is signed
/// in, it asks Steam for what the account owns and hands the answer to the window.
pub const STEAM_SCRIPT: &str = r#"
(function () {
  if (window.top !== window || location.protocol !== 'https:' || location.hostname !== 'store.steampowered.com') return;
  var sent = false;
  function look() {
    if (sent) return;
    var config = document.getElementById('application_config');
    if (!config) return;
    var user;
    try { user = JSON.parse(config.getAttribute('data-userinfo') || '{}'); } catch (e) { return; }
    // Steam says nobody is signed in: said once, for a window nobody sees, which
    // then has nothing to wait for. (A window that is seen goes on waiting.)
    if (user && user.logged_in === false && !window.__bilbySaidNobody) {
      window.__bilbySaidNobody = true;
      window.ipc.postMessage('{"nobody":true}');
    }
    if (!user || !user.logged_in || !user.steamid) return;
    sent = true;
    fetch('/dynamicstore/userdata/?t=' + Date.now(), { credentials: 'include', cache: 'no-store' })
      .then(function (answer) { return answer.json(); })
      .then(function (data) {
        var said = { steamid: String(user.steamid), owned: data.rgOwnedApps || [] };
        // The wishlist only where Steam gave one: its silence is not an empty list.
        if (Array.isArray(data.rgWishlist)) said.wishlist = data.rgWishlist;
        window.ipc.postMessage(JSON.stringify(said));
      })
      .catch(function () { sent = false; });
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', look);
  else look();
  window.addEventListener('load', look);
})();
"#;

/// Run in the account's Games page on Steam's community site, once it has loaded
/// (the window runs it there; see `run`): how long each game was played, from the
/// data Steam's own scripts build the page from, and only from what that data holds
/// for this account (Steam keys each part of it by whose it is). `None` for anything
/// that is not an account number.
pub fn played_script(steamid: &str) -> Option<String> {
    let number: u64 = steamid.parse().ok().filter(|_| steamid.len() == 17)?;
    // Steam's pages name an account by its full number or by its short one.
    let short = number.checked_sub(76_561_197_960_265_728)?;
    Some(PLAYED_SCRIPT.replace("__LONG__", steamid).replace("__SHORT__", &short.to_string()))
}

const PLAYED_SCRIPT: &str = r#"
(function () {
  if (window.top !== window || location.protocol !== 'https:' || location.hostname !== 'steamcommunity.com') return;
  if (!/^\/(profiles|id)\/[^\/]+\/games\/?$/.test(location.pathname)) return;
  var whose = /(^|[^0-9])(__LONG__|__SHORT__)([^0-9]|$)/;
  try {
    var context = window.SSR && window.SSR.renderContext;
    if (typeof context === 'string') context = JSON.parse(context);
    var data = context && context.queryData;
    if (typeof data === 'string') data = JSON.parse(data);
    var played = [];
    function walk(value, depth) {
      if (!value || depth > 12 || played.length > 50000) return;
      if (Array.isArray(value)) { value.forEach(function (one) { walk(one, depth + 1); }); return; }
      if (typeof value !== 'object') return;
      if ('appid' in value && 'playtime_forever' in value) {
        if (value.playtime_forever > 0 || value.rtime_last_played > 0) {
          played.push([value.appid, value.playtime_forever || 0, value.rtime_last_played || 0]);
        }
        return;
      }
      Object.keys(value).forEach(function (key) { walk(value[key], depth + 1); });
    }
    var found = false;
    ((data && data.queries) || []).forEach(function (query) {
      if (!whose.test(JSON.stringify(query.queryKey || ''))) return;
      found = true;
      walk(query.state && query.state.data, 0);
    });
    // Nothing kept for this account on the page: no word, and the list goes on alone.
    if (found) window.ipc.postMessage(JSON.stringify({ played: played }));
  } catch (e) {}
})();
"#;

/// The account's Games page, where how long each game was played is read.
pub fn steam_games_page(steamid: &str) -> String {
    format!("https://steamcommunity.com/profiles/{steamid}/games/?tab=all&l=english")
}

/// The host of an https address, lower-cased. Anything else has none.
pub fn https_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // A name before an @ is a trick to make one address look like another.
    if authority.contains('@') || authority.is_empty() {
        return None;
    }
    let host = authority.split(':').next()?.to_ascii_lowercase();
    (!host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')).then_some(host)
}

/// May the sign-in window go to this address? Steam's own sites, and the
/// "are you a robot" checks its sign-in page can show.
pub fn steam_may_visit(url: &str) -> bool {
    if url == "about:blank" {
        return true;
    }
    let Some(host) = https_host(url) else { return false };
    let within = |site: &str| host == site || host.ends_with(&format!(".{site}"));
    let path = url.strip_prefix("https://").and_then(|rest| rest.find('/').map(|at| &rest[at..])).unwrap_or("/");
    within("steampowered.com")
        || within("steamcommunity.com")
        || within("hcaptcha.com")
        || host == "www.recaptcha.net"
        || (host == "www.google.com" && path.starts_with("/recaptcha/"))
}

/// What the page handed over, checked: an account number, the ids it owns, and the
/// ids on its wishlist, as one line of JSON. Nothing else a page says is passed on.
pub fn steam_result(page: &str, message: &str) -> Option<String> {
    if https_host(page).as_deref() != Some(STEAM_STORE_HOST) {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    let id = value.get("steamid")?.as_str()?;
    if id.len() < 5 || id.len() > 20 || !id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let ids = |list: &serde_json::Value| -> Vec<u64> {
        list.as_array()
            .map(|list| list.iter().filter_map(|v| v.as_u64()).filter(|id| *id <= u32::MAX as u64).collect())
            .unwrap_or_default()
    };
    value.get("owned")?.as_array()?;
    let mut line = serde_json::json!({ "steamid": id, "owned": ids(&value["owned"]) });
    let played = rows_of(&value);
    if !played.is_empty() {
        line["played"] = serde_json::json!(played);
    }
    // Said only where the page said it: an older page's silence is not an empty list.
    if value.get("wishlist").is_some_and(|list| list.is_array()) {
        line["wishlist"] = serde_json::json!(ids(&value["wishlist"]).into_iter().take(50_000).collect::<Vec<_>>());
    }
    Some(line.to_string())
}

/// How long each was played, where a page said: a game's id, minutes, and when last,
/// each a plain number. Anything else in a row drops the row.
fn rows_of(value: &serde_json::Value) -> Vec<[u64; 3]> {
    value
        .get("played")
        .and_then(|played| played.as_array())
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let row = row.as_array().filter(|row| row.len() == 3)?;
                    let numbers = [row[0].as_u64()?, row[1].as_u64()?, row[2].as_u64()?];
                    (numbers[0] <= u32::MAX as u64).then_some(numbers)
                })
                .take(50_000)
                .collect()
        })
        .unwrap_or_default()
}

/// What the Games page handed over, checked: only from the community site's Games
/// page, and only rows of plain numbers. `None` for any other page or word.
pub fn steam_played(page: &str, message: &str) -> Option<Vec<[u64; 3]>> {
    if !is_games_page(page) {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    value.get("played")?.as_array()?;
    Some(rows_of(&value))
}

/// An account's Games page on Steam's community site, by either of its addresses.
fn is_games_page(page: &str) -> bool {
    let Some(path) = page.strip_prefix("https://steamcommunity.com/") else { return false };
    if https_host(page).as_deref() != Some("steamcommunity.com") {
        return false;
    }
    let path = path.split(['?', '#']).next().unwrap_or("");
    let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    parts.len() == 3 && matches!(parts[0], "profiles" | "id") && parts[2] == "games"
}

/// The store's line with how long each game was played put in.
pub fn with_played(line: &str, played: &[[u64; 3]]) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(line) else { return line.to_string() };
    if !played.is_empty() {
        value["played"] = serde_json::json!(played);
    }
    value.to_string()
}

/// Did Steam's own store page say that nobody is signed in?
pub fn nobody_signed_in(page: &str, message: &str) -> bool {
    https_host(page).as_deref() == Some(STEAM_STORE_HOST)
        && serde_json::from_str::<serde_json::Value>(message)
            .is_ok_and(|said| said.get("nobody").and_then(|nobody| nobody.as_bool()) == Some(true))
}

/// GOG's sign-in page, as its own launcher opens it. Once the person has signed in,
/// GOG sends the window to [`GOG_DONE`] with a one-time code in the address.
pub const GOG_START: &str = "https://auth.gog.com/auth?client_id=46899977096215655&redirect_uri=https%3A%2F%2Fembed.gog.com%2Fon_login_success%3Forigin%3Dclient&response_type=code&layout=client2";

/// Where GOG sends a browser that has signed in.
pub const GOG_DONE: &str = "https://embed.gog.com/on_login_success?";

/// May the sign-in window go to this address? GOG's own sites, and the "are you a
/// robot" check its sign-in page shows: Cloudflare's Turnstile since late 2026, in a
/// frame of its own (blocked, "Log in now" does nothing at all); Google's reCAPTCHA
/// before that, and still let through in case a page of GOG's uses it.
/// [Found out by a real sign-in on 2026-12-04, when the button did nothing.]
pub fn gog_may_visit(url: &str) -> bool {
    // A frame with no address of its own, or one the page writes in place
    // ("srcdoc"): Cloudflare's check is built in such a frame.
    if url == "about:blank" || url == "about:srcdoc" {
        return true;
    }
    let Some(host) = https_host(url) else { return false };
    let path = url.strip_prefix("https://").and_then(|rest| rest.find('/').map(|at| &rest[at..])).unwrap_or("/");
    host == "gog.com"
        || host.ends_with(".gog.com")
        // Only where Cloudflare keeps the check itself, not the whole of that host.
        || (host == "challenges.cloudflare.com" && path.starts_with("/cdn-cgi/challenge-platform/"))
        || host == "www.recaptcha.net"
        || (host == "www.google.com" && path.starts_with("/recaptcha/"))
}

/// The one-time code in the address GOG sends a signed-in browser to, as one line of
/// JSON. The code is good for a single question and only for a few minutes.
pub fn gog_result(url: &str) -> Option<String> {
    let query = url.strip_prefix(GOG_DONE)?;
    let query = query.split('#').next()?;
    let code = query.split('&').find_map(|pair| pair.strip_prefix("code="))?;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    ((8..=400).contains(&code.len()) && code.chars().all(plain))
        .then(|| serde_json::json!({ "code": code }).to_string())
}

/// Epic's sign-in page, as Legendary and Heroic open it: once the person has signed in,
/// Epic sends the window to [`EPIC_DONE`], a page that is one line of JSON with a one-time
/// code in it. (The number is the one Epic's own launcher goes by.)
pub const EPIC_START: &str = "https://www.epicgames.com/id/login?redirectUrl=https%3A//www.epicgames.com/id/api/redirect%3FclientId%3D34a02cf8f4414e29b15921876da36f9a%26responseType%3Dcode";

/// Where Epic sends a browser that has signed in.
pub const EPIC_DONE: &str = "https://www.epicgames.com/id/api/redirect?";

/// Run in Epic's pages: on the last of them, and only there, hands the window what the
/// page says.
pub const EPIC_SCRIPT: &str = r#"
(function () {
  if (window.top !== window || location.protocol !== 'https:' || location.hostname !== 'www.epicgames.com') return;
  if (location.pathname !== '/id/api/redirect') return;
  // (Where the window is Chromium's, the line is in a <pre> with the browser's own words beside it.)
  function say() {
    var line = document.querySelector('pre') || document.body;
    window.ipc.postMessage((line && line.textContent || '').slice(0, 5000));
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', say);
  else say();
})();
"#;

/// May the sign-in window go to this address? Epic's own sites, and the "are you a
/// robot" checks its sign-in page can show. Signing in to Epic as a Google, Apple or
/// console account goes through those companies' pages, and is not possible here.
pub fn epic_may_visit(url: &str) -> bool {
    if url == "about:blank" || url == "about:srcdoc" {
        return true;
    }
    let Some(host) = https_host(url) else { return false };
    let within = |site: &str| host == site || host.ends_with(&format!(".{site}"));
    let path = url.strip_prefix("https://").and_then(|rest| rest.find('/').map(|at| &rest[at..])).unwrap_or("/");
    within("epicgames.com")
        || within("hcaptcha.com")
        || within("arkoselabs.com")
        || (host == "challenges.cloudflare.com" && path.starts_with("/cdn-cgi/challenge-platform/"))
}

/// The one-time code on Epic's last page, as one line of JSON; only from that page.
pub fn epic_result(page: &str, message: &str) -> Option<String> {
    page.strip_prefix(EPIC_DONE)?;
    let said: serde_json::Value = serde_json::from_str(message.trim()).ok()?;
    let code = said.get("authorizationCode")?.as_str()?;
    (code.len() == 32 && code.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| serde_json::json!({ "code": code }).to_string())
}

/// What is made up for one sign-in at Amazon: the number this device goes by there, and a
/// secret that only its SHA-256 is said of beforehand, so that the one-time code is worth
/// nothing to whoever else sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmazonAsk {
    pub serial: String,
    pub verifier: String,
}

impl AmazonAsk {
    /// `None` where the system gives no random numbers.
    pub fn new() -> Option<AmazonAsk> {
        let mut made = [0u8; 48];
        getrandom::fill(&mut made).ok()?;
        Some(AmazonAsk { serial: hex(&made[..16]).to_uppercase(), verifier: hex(&made[16..]) })
    }

    /// Amazon's sign-in page as Nile and Heroic open it, in the name of the Amazon Games
    /// app. Once the person has signed in, Amazon sends the window to its front page with
    /// a one-time code in the address.
    pub fn start(&self) -> String {
        use sha2::Digest;
        let device = hex(format!("{}#A2UMVHOX7UP4V7", self.serial).as_bytes());
        let proof = base64_url(&sha2::Sha256::digest(self.verifier.as_bytes()));
        format!(
            "https://www.amazon.com/ap/signin?openid.ns=http%3A%2F%2Fspecs.openid.net%2Fauth%2F2.0\
             &openid.claimed_id=http%3A%2F%2Fspecs.openid.net%2Fauth%2F2.0%2Fidentifier_select\
             &openid.identity=http%3A%2F%2Fspecs.openid.net%2Fauth%2F2.0%2Fidentifier_select\
             &openid.mode=checkid_setup&openid.oa2.scope=device_auth_access\
             &openid.ns.oa2=http%3A%2F%2Fwww.amazon.com%2Fap%2Fext%2Foauth%2F2\
             &openid.oa2.response_type=code&openid.oa2.code_challenge_method=S256\
             &openid.oa2.client_id=device%3A{device}&language=en_US&marketPlaceId=ATVPDKIKX0DER\
             &openid.return_to=https%3A%2F%2Fwww.amazon.com&openid.pape.max_auth_age=0\
             &openid.assoc_handle=amzn_sonic_games_launcher&pageId=amzn_sonic_games_launcher\
             &openid.oa2.code_challenge={proof}"
        )
    }

    /// The one-time code in the address Amazon ends with, with what it is good with, as one
    /// line of JSON; nothing for any other address.
    pub fn result(&self, url: &str) -> Option<String> {
        let rest = url.strip_prefix(AMAZON_DONE)?;
        let query = rest.strip_prefix("/?").or_else(|| rest.strip_prefix('?'))?.split('#').next()?;
        let code = query.split('&').find_map(|pair| pair.strip_prefix("openid.oa2.authorization_code="))?;
        let plain = code.starts_with(|c: char| c.is_ascii_alphanumeric())
            && code.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        ((8..=400).contains(&code.len()) && plain)
            .then(|| serde_json::json!({ "code": code, "verifier": self.verifier, "serial": self.serial }).to_string())
    }
}

/// Where Amazon sends a browser that has signed in.
const AMAZON_DONE: &str = "https://www.amazon.com";

/// May the sign-in window go to this address? Amazon's own sites, whose sign-in page has
/// its own puzzles against robots. [An account made in another country signs in at
/// amazon.com too, as Heroic has it; not tried with one.]
pub fn amazon_may_visit(url: &str) -> bool {
    if url == "about:blank" || url == "about:srcdoc" {
        return true;
    }
    https_host(url).is_some_and(|host| host == "amazon.com" || host.ends_with(".amazon.com"))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Base64 with `-` and `_`, and nothing added at the end, as OAuth wants it.
fn base64_url(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let number = three.iter().fold(0u32, |sum, byte| sum << 8 | u32::from(*byte)) << (8 * (3 - three.len()));
        for at in 0..=three.len() {
            text.push(char::from(LETTERS[(number >> (18 - 6 * at) & 63) as usize]));
        }
    }
    text
}

/// Whose sign-in page the window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Site {
    Steam,
    Gog,
    Epic,
    Amazon(AmazonAsk),
}

impl Site {
    fn name(&self) -> &'static str {
        match self {
            Site::Steam => "Steam",
            Site::Gog => "GOG",
            Site::Epic => "Epic Games",
            Site::Amazon(_) => "Amazon",
        }
    }

    fn start(&self) -> String {
        match self {
            Site::Steam => STEAM_START.to_string(),
            Site::Gog => GOG_START.to_string(),
            Site::Epic => EPIC_START.to_string(),
            Site::Amazon(ask) => ask.start(),
        }
    }

    fn may_visit(&self, url: &str) -> bool {
        match self {
            Site::Steam => steam_may_visit(url),
            Site::Gog => gog_may_visit(url),
            Site::Epic => epic_may_visit(url),
            Site::Amazon(_) => amazon_may_visit(url),
        }
    }

    /// What is run in its pages. GOG's and Amazon's are asked nothing: their answer is the
    /// address they send the window to.
    fn script(&self) -> &'static str {
        match self {
            Site::Steam => STEAM_SCRIPT,
            Site::Gog | Site::Amazon(_) => "",
            Site::Epic => EPIC_SCRIPT,
        }
    }
}

impl Site {
    /// The place on a Mac where a store's cookies are kept, one for each store: WebKit
    /// there takes no folder, and would keep them with everything else the app shows.
    /// The numbers were made up once and stand for ever: with others, everybody is
    /// signed out. Before macOS 14 there are no such places, and WebKit keeps both
    /// stores' cookies in the app's own one.
    #[cfg(any(test, target_os = "macos"))]
    fn kept_at(&self) -> [u8; 16] {
        match self {
            Site::Steam => *b"\xc7\x2d\x5a\x16\x90\xe3\x4f\x0b\xa8\x41\x3e\x67\x1c\xd2\x58\x01",
            Site::Gog => *b"\xc7\x2d\x5a\x16\x90\xe3\x4f\x0b\xa8\x41\x3e\x67\x1c\xd2\x58\x02",
            Site::Epic => *b"\xc7\x2d\x5a\x16\x90\xe3\x4f\x0b\xa8\x41\x3e\x67\x1c\xd2\x58\x03",
            // (Its window keeps nothing: see `with_incognito`.)
            Site::Amazon(_) => *b"\xc7\x2d\x5a\x16\x90\xe3\x4f\x0b\xa8\x41\x3e\x67\x1c\xd2\x58\x04",
        }
    }
}

/// `builder`, with this store's own place for its cookies where WebKit takes no folder.
fn kept_apart<'a>(builder: wry::WebViewBuilder<'a>, site: &Site) -> wry::WebViewBuilder<'a> {
    #[cfg(target_os = "macos")]
    let builder = wry::WebViewBuilderExtDarwin::with_data_store_identifier(builder, site.kept_at());
    #[cfg(not(target_os = "macos"))]
    let _ = site;
    builder
}

enum Happened {
    Done(String),
    /// How long each game was played, from the Games page.
    Played(Vec<[u64; 3]>),
    At(String),
    /// Steam's page says nobody is signed in (heeded only by a window nobody sees).
    Nobody,
}

/// What the window is called: as the app that opened it says, in the person's language
/// (`CRUMPET_SIGNIN_TITLE`; `CRUMPET_SIGNIN_TITLE_FIRST` while someone has to sign in
/// before a review can be posted), else in English.
fn title(said_in: &str, english: String) -> String {
    std::env::var(said_in).ok().filter(|said| !said.trim().is_empty()).unwrap_or(english)
}

/// Show Steam's sign-in page and wait. Prints the result and ends the program: with 0
/// when the list was handed over, 3 when the person closed the window, 2 when the
/// window could not be made.
pub fn run_steam(data_dir: &Path) -> ! {
    run(Site::Steam, data_dir, false)
}

/// Show a store's sign-in page and wait. Prints what the store handed over and ends
/// the program: with 0 when it did, 3 when the person closed the window, 2 when the
/// window could not be made. `unseen` (Steam only): no window is shown, it starts on
/// the store's front page as whoever signed in before, and ends with 4 when Steam
/// says nobody is signed in, 5 when nothing came in time.
pub fn run(site: Site, data_dir: &Path, unseen: bool) -> ! {
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder};

    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<Happened>::with_user_event().build();
    // Unseen on a Mac: no icon in the Dock, and it never comes to the front.
    // [Not run on a Mac: there is none here.]
    #[cfg(target_os = "macos")]
    if unseen {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    // Tall enough for Steam's page to show its QR code under the form (at 760 it was
    // cut off), but never taller than the screen leaves room for.
    // [Height of Steam's page read from a picture of it at 1920×1080; not tried on a
    // smaller screen.]
    let room = event_loop
        .primary_monitor()
        .map(|screen| screen.size().to_logical::<f64>(screen.scale_factor()).height - 80.0)
        .unwrap_or(760.0);
    let height = 980.0_f64.min(room).max(600.0);
    let called = title("CRUMPET_SIGNIN_TITLE", format!("Sign in to {}", site.name()));
    let window = match WindowBuilder::new()
        .with_title(&called)
        .with_inner_size(LogicalSize::new(520.0, height))
        .with_visible(!unseen)
        .build(&event_loop)
    {
        Ok(window) => window,
        Err(why) => {
            eprintln!("could not open a window: {why}");
            std::process::exit(2);
        }
    };

    let mut context = WebContext::new(Some(data_dir.to_path_buf()));
    let done = event_loop.create_proxy();
    let arrived = event_loop.create_proxy();
    let moved = event_loop.create_proxy();
    let (going, asked) = (site.clone(), site.clone());
    let builder = kept_apart(WebViewBuilder::new_with_web_context(&mut context), &site)
        // Unseen, it goes straight to the store's front page: whoever was signed in
        // before still is, and is never shown a sign-in page nobody can see.
        .with_url(if unseen { STEAM_FRONT.to_string() } else { site.start() })
        .with_initialization_script(site.script())
        .with_devtools(false)
        // Amazon's pages would keep the person signed in to all of Amazon in this window:
        // it forgets everything when it closes.
        .with_incognito(matches!(site, Site::Amazon(_)))
        .with_navigation_handler(move |url| {
            if let Site::Amazon(ask) = &going {
                // (A code of somebody else's is worth nothing without the secret made up here.)
                if let Some(result) = ask.result(&url) {
                    let _ = arrived.send_event(Happened::Done(result));
                    return false;
                }
            }
            if going == Site::Gog {
                // [Any frame's move is seen here, not only the window's own: a frame
                // of the human check could send itself to this address with a code of
                // its maker's and have Crumpet Market signed in to another account. The check's
                // makers are trusted not to. The window library says only where a
                // move goes, not which frame makes it.]
                if let Some(result) = gog_result(&url) {
                    let _ = arrived.send_event(Happened::Done(result));
                    return false;
                }
            }
            going.may_visit(&url)
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = moved.send_event(Happened::At(url));
            }
        })
        .with_ipc_handler(move |request| {
            if asked == Site::Epic {
                if let Some(result) = epic_result(&request.uri().to_string(), request.body()) {
                    let _ = done.send_event(Happened::Done(result));
                }
                return;
            }
            if asked != Site::Steam {
                return;
            }
            if let Some(result) = steam_result(&request.uri().to_string(), request.body()) {
                let _ = done.send_event(Happened::Done(result));
            } else if let Some(played) = steam_played(&request.uri().to_string(), request.body()) {
                let _ = done.send_event(Happened::Played(played));
            } else if unseen && nobody_signed_in(&request.uri().to_string(), request.body()) {
                let _ = done.send_event(Happened::Nobody);
            }
        });

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android"))]
    let built = builder.build(&window);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android")))]
    let built = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(area) => builder.build_gtk(area),
            None => {
                eprintln!("could not open a window: nowhere to put the page");
                std::process::exit(2);
            }
        }
    };
    let view = match built {
        Ok(view) => view,
        Err(why) => {
            eprintln!("could not show a web page: {why}");
            std::process::exit(2);
        }
    };

    // Unseen, it does not wait for ever: with no answer in time (no network, Steam
    // away for its weekly upkeep) it ends saying so (5), which is not "nobody".
    let mut patience = std::time::Instant::now() + std::time::Duration::from_secs(45);
    // The list, once the store has handed it over, while the Games page is asked how
    // long each was played. It is handed on without the hours when the page has not
    // said in a while: the list matters more.
    let mut listed: Option<String> = None;
    let mut listed_for = String::new();
    event_loop.run(move |event, _, flow| {
        *flow = if unseen || listed.is_some() { ControlFlow::WaitUntil(patience) } else { ControlFlow::Wait };
        match event {
            Event::NewEvents(tao::event::StartCause::ResumeTimeReached { .. }) if listed.is_some() => {
                println!("{}", listed.take().unwrap_or_default());
                std::process::exit(0);
            }
            Event::NewEvents(tao::event::StartCause::ResumeTimeReached { .. }) if unseen => std::process::exit(5),
            Event::UserEvent(Happened::Done(result)) if site != Site::Steam => {
                println!("{result}");
                std::process::exit(0);
            }
            Event::UserEvent(Happened::Done(result)) if listed.is_none() => {
                let steamid = serde_json::from_str::<serde_json::Value>(&result)
                    .ok()
                    .and_then(|said| said.get("steamid").and_then(|id| id.as_str()).map(str::to_string))
                    .unwrap_or_default();
                // Nothing left for the person to do: the window goes, and the rest
                // happens unseen.
                window.set_visible(false);
                listed = Some(result);
                listed_for = steamid.clone();
                patience = std::time::Instant::now() + std::time::Duration::from_secs(30);
                if view.load_url(&steam_games_page(&steamid)).is_err() {
                    println!("{}", listed.take().unwrap_or_default());
                    std::process::exit(0);
                }
            }
            Event::UserEvent(Happened::Played(played)) if listed.is_some() => {
                println!("{}", with_played(&listed.take().unwrap_or_default(), &played));
                std::process::exit(0);
            }
            Event::UserEvent(Happened::Done(_) | Happened::Played(_)) => {}
            // (Once the list is here, it is handed on whatever a page says.)
            Event::UserEvent(Happened::Nobody) if listed.is_none() => std::process::exit(4),
            Event::UserEvent(Happened::Nobody) => {}
            // There is no address bar, so the title says whose page this is.
            Event::UserEvent(Happened::At(url)) => {
                if listed.is_some() && is_games_page(&url) {
                    if let Some(script) = played_script(&listed_for) {
                        let _ = view.evaluate_script(&script);
                    }
                }
                let host = https_host(&url).unwrap_or_default();
                window.set_title(&if host.is_empty() { called.clone() } else { format!("{called}  ·  {host}") });
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => std::process::exit(3),
            _ => {}
        }
    })
}

/// Sign the window out of a store, where its cookies are not in the folder it is given
/// (a Mac; elsewhere the folder is all there is, and whoever asks removes that). Ends
/// the program: with 0 once WebKit says no cookie is left, 6 when it still has some
/// after a while, 2 when it could not be asked.
#[cfg(not(target_os = "macos"))]
fn forget(_: Site) -> ! {
    std::process::exit(0)
}

/// The store's own place is cleared, and the app's ordinary one too: the window kept
/// its cookies there before each store had a place of its own, and still does before
/// macOS 14. (The other store's old cookies go with it, and signing in there again may
/// then ask for the password once more.)
/// [Built for a Mac, not run on one: there is none here.]
#[cfg(target_os = "macos")]
fn forget(site: Site) -> ! {
    use std::time::{Duration, Instant};
    use tao::event::{Event, StartCause};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
    use tao::window::WindowBuilder;
    use wry::WebViewBuilder;

    let mut event_loop = EventLoopBuilder::<()>::with_user_event().build();
    event_loop.set_activation_policy(ActivationPolicy::Accessory);
    let window = WindowBuilder::new().with_visible(false).build(&event_loop);
    let Ok(window) = window else { std::process::exit(2) };
    let blank = || WebViewBuilder::new().with_url("about:blank").with_devtools(false);
    let views = [kept_apart(blank(), &site), blank()].map(|builder| match builder.build(&window) {
        Ok(view) if view.clear_all_browsing_data().is_ok() => view,
        _ => std::process::exit(2),
    });
    // WebKit does not say when it is done: its cookies are looked at until none is left.
    let last = Instant::now() + Duration::from_secs(10);
    let mut next = Instant::now();
    event_loop.run(move |event, _, flow| {
        if let Event::NewEvents(StartCause::ResumeTimeReached { .. }) = event {
            if views.iter().all(|view| view.cookies().is_ok_and(|left| left.is_empty())) {
                std::process::exit(0);
            }
            if Instant::now() > last {
                std::process::exit(6);
            }
            next = Instant::now() + Duration::from_millis(250);
        }
        *flow = ControlFlow::WaitUntil(next);
        let _ = &window;
    })
}

/// Post the review waiting in `data_dir` on a store, as its own page (see `post`).
/// The window stays unseen while the store still knows who is signed in from
/// before; it shows itself when someone has to sign in, or when nothing has come of
/// it after a while. Prints one line and ends the program: with 0 once the store has
/// answered, 3 when the person closed the window, 2 when there was nothing to post
/// or no window could be made.
pub fn run_post(store: post::Store, data_dir: &Path) -> ! {
    use std::time::{Duration, Instant};
    use tao::dpi::LogicalSize;
    use tao::event::{Event, StartCause, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder};

    let name = match store {
        post::Store::Steam => "Steam",
        post::Store::Gog => "GOG",
    };
    let Some(draft) = post::take_draft(data_dir, store) else {
        eprintln!("there is no review to post");
        std::process::exit(2);
    };
    let sign_in_first = title("CRUMPET_SIGNIN_TITLE_FIRST", format!("Sign in to {name} to post your review"));
    let event_loop = EventLoopBuilder::<Posting>::with_user_event().build();
    let window = match WindowBuilder::new()
        .with_title(title("CRUMPET_SIGNIN_TITLE", format!("Posting your review on {name}")))
        .with_inner_size(LogicalSize::new(520.0, 760.0))
        .with_visible(false)
        .build(&event_loop)
    {
        Ok(window) => window,
        Err(why) => {
            eprintln!("could not open a window: {why}");
            std::process::exit(2);
        }
    };
    let may_visit = move |url: &str| match store {
        post::Store::Steam => steam_may_visit(url),
        post::Store::Gog => gog_may_visit(url),
    };
    let mut context = WebContext::new(Some(data_dir.to_path_buf()));
    let heard = event_loop.create_proxy();
    let moved = event_loop.create_proxy();
    let site = match store {
        post::Store::Steam => Site::Steam,
        post::Store::Gog => Site::Gog,
    };
    let builder = kept_apart(WebViewBuilder::new_with_web_context(&mut context), &site)
        .with_url(draft.start(store))
        .with_initialization_script(post::script(store, &draft))
        .with_devtools(false)
        .with_navigation_handler(move |url| may_visit(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = moved.send_event(Posting::At(url));
            }
        })
        .with_ipc_handler(move |request| {
            if let Some(said) = post::said(store, &request.uri().to_string(), request.body()) {
                let _ = heard.send_event(Posting::Said(said));
            }
        });

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android"))]
    let built = builder.build(&window);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android")))]
    let built = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(area) => builder.build_gtk(area),
            None => {
                eprintln!("could not open a window: nowhere to put the page");
                std::process::exit(2);
            }
        }
    };
    let _view = match built {
        Ok(view) => view,
        Err(why) => {
            eprintln!("could not show a web page: {why}");
            std::process::exit(2);
        }
    };

    // Unseen for this long at most: after that the person is shown what the page
    // is waiting on (a question about age, a check that they are no robot).
    // Once past, there is no more moment to wait for: only for what happens. (A moment
    // that has passed is answered at once, again and again.)
    let mut patience = Some(Instant::now() + Duration::from_secs(40));
    event_loop.run(move |event, _, flow| {
        if matches!(event, Event::NewEvents(StartCause::ResumeTimeReached { .. })) {
            patience = None;
        }
        *flow = patience.map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        match event {
            Event::UserEvent(Posting::Said(post::Said::SignIn)) => {
                window.set_title(&sign_in_first);
                window.set_visible(true);
            }
            Event::UserEvent(Posting::Said(said)) => {
                if let Some(line) = post::line(&said) {
                    println!("{line}");
                }
                std::process::exit(0);
            }
            Event::UserEvent(Posting::At(url)) => {
                let host = https_host(&url).unwrap_or_default();
                if window.is_visible() && !host.is_empty() {
                    window.set_title(&format!("{sign_in_first}  ·  {host}"));
                }
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => window.set_visible(true),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => std::process::exit(3),
            _ => {}
        }
    })
}

/// Read, make or take away the account's Steam Web API key (see `apikey`), on
/// Steam's own page in the window, unseen while it is signed in from before. Prints
/// one line and ends the program: with 0 once the page has answered, 5 when nothing
/// came in time, 2 when no window could be made. Where the page is not as expected
/// while a key is being made, the window shows itself, on Steam's own page, for the
/// person to do it there.
pub fn run_key(task: apikey::Task, data_dir: &Path) -> ! {
    use std::time::Instant;
    use tao::dpi::LogicalSize;
    use tao::event::{Event, StartCause, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder};

    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<apikey::Said>::with_user_event().build();
    // Unseen on a Mac: no icon in the Dock. [Not run on a Mac: there is none here.]
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    let window = match WindowBuilder::new()
        .with_title(title("CRUMPET_SIGNIN_TITLE", "Your Steam Web API key".to_string()))
        .with_inner_size(LogicalSize::new(720.0, 760.0))
        .with_visible(false)
        .build(&event_loop)
    {
        Ok(window) => window,
        Err(why) => {
            eprintln!("could not open a window: {why}");
            std::process::exit(2);
        }
    };
    let mut context = WebContext::new(Some(data_dir.to_path_buf()));
    let heard = event_loop.create_proxy();
    let moved = event_loop.create_proxy();
    let builder = kept_apart(WebViewBuilder::new_with_web_context(&mut context), &Site::Steam)
        .with_url(apikey::PAGE)
        .with_initialization_script(apikey::script(task))
        .with_devtools(false)
        .with_navigation_handler(|url| steam_may_visit(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |event, url| {
            // Sent to Steam's sign-in page: nobody is signed in on the community site,
            // or nobody yet (see `at_sign_in` below).
            let path = url.strip_prefix("https://").and_then(|rest| rest.find('/').map(|at| rest[at..].to_string()));
            if matches!(event, PageLoadEvent::Finished)
                && path.as_deref().is_some_and(|path| path.starts_with("/login"))
            {
                let _ = moved.send_event(apikey::Said::Word("signed-out"));
            }
            // On the key's page: back from the sign-in page, if it went there.
            if matches!(event, PageLoadEvent::Finished)
                && path.as_deref().is_some_and(|path| path.starts_with("/dev/apikey"))
            {
                let _ = moved.send_event(apikey::Said::Word("arrived")); // (not shown)
            }
        })
        .with_ipc_handler(move |request| {
            if let Some(said) = apikey::said(&request.uri().to_string(), request.body()) {
                let _ = heard.send_event(said);
            }
        });

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android"))]
    let built = builder.build(&window);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android")))]
    let built = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(area) => builder.build_gtk(area),
            None => {
                eprintln!("could not open a window: nowhere to put the page");
                std::process::exit(2);
            }
        }
    };
    let _view = match built {
        Ok(view) => view,
        Err(why) => {
            eprintln!("could not show a web page: {why}");
            std::process::exit(2);
        }
    };

    let mut patience = Instant::now() + task.patience();
    // Asked for in this run (Steam waited on the phone, or the person was shown the
    // page to do it there): a key that then appears is one Crumpet Market made.
    let mut asked_for = false;
    // On Steam's sign-in page. The first visit to the community site after signing
    // in on the store comes here, and Steam's page sends the window on, signed in,
    // within a second or two; so "nobody is signed in" is said only when it stays.
    // \[Seen with a window that went to the community site's profile page; not
    // with this one straight after a fresh sign-in.\]
    let mut at_sign_in = false;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(patience);
        match event {
            // Shown, for the person to make the key on Steam's page: signing in there is
            // theirs to do, in the time they have.
            Event::UserEvent(apikey::Said::Word("signed-out")) if window.is_visible() => {}
            Event::UserEvent(apikey::Said::Word("arrived")) => {
                // (not shown)
                if at_sign_in {
                    at_sign_in = false;
                    patience = Instant::now() + task.patience();
                }
            }
            Event::UserEvent(apikey::Said::Word("signed-out")) if !at_sign_in => {
                at_sign_in = true;
                patience = patience.min(Instant::now() + std::time::Duration::from_secs(15));
            }
            Event::UserEvent(apikey::Said::Word("signed-out")) => {}
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) if at_sign_in => {
                if let Some(line) = apikey::line(&apikey::Said::Word("signed-out")) {
                    println!("{line}");
                }
                std::process::exit(0);
            }
            Event::UserEvent(apikey::Said::Approve) => {
                asked_for = true;
                // Back from the sign-in page, and now waiting on the phone: the full wait.
                if at_sign_in {
                    at_sign_in = false;
                    patience = Instant::now() + task.patience();
                }
            }
            Event::UserEvent(apikey::Said::Key { key, made: false }) if asked_for => {
                if let Some(line) = apikey::line(&apikey::Said::Key { key, made: true }) {
                    println!("{line}");
                }
                std::process::exit(0);
            }
            // The page is not as expected while a key is being made: shown, on
            // Steam's own page, for the person to do it there; read once they have.
            Event::UserEvent(apikey::Said::Word("unknown")) if task == apikey::Task::Make && !window.is_visible() => {
                window.set_visible(true);
                asked_for = true;
                at_sign_in = false;
                patience = Instant::now() + std::time::Duration::from_secs(600);
            }
            Event::UserEvent(said) => {
                if let Some(line) = apikey::line(&said) {
                    println!("{line}");
                }
                std::process::exit(0);
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => std::process::exit(5),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => std::process::exit(3),
            _ => {}
        }
    })
}

enum Posting {
    Said(post::Said),
    At(String),
}

/// The command line of the sign-in window: `steam --data-dir <dir>`, or `gog`, `epic` or
/// `amazon` in place of `steam`; `post-steam` and `post-gog` post the review that waits in that
/// folder. Ends the program.
pub fn main_with(args: &[String]) -> ! {
    let dir = args.iter().position(|a| a == "--data-dir").and_then(|at| args.get(at + 1));
    match (args.first().map(String::as_str), dir) {
        (Some("steam"), Some(dir)) => run(Site::Steam, Path::new(dir), false),
        // Ask Steam again, unseen, as whoever signed in before: the same line, or
        // nothing (4) where nobody is signed in any more.
        (Some("steam-refresh"), Some(dir)) => run(Site::Steam, Path::new(dir), true),
        (Some("gog"), Some(dir)) => run(Site::Gog, Path::new(dir), false),
        (Some("epic"), Some(dir)) => run(Site::Epic, Path::new(dir), false),
        (Some("amazon"), Some(dir)) => match AmazonAsk::new() {
            Some(ask) => run(Site::Amazon(ask), Path::new(dir), false),
            None => {
                eprintln!("the system gave no random numbers");
                std::process::exit(2);
            }
        },
        (Some("post-steam"), Some(dir)) => run_post(post::Store::Steam, Path::new(dir)),
        (Some("steam-key-read"), Some(dir)) => run_key(apikey::Task::Read, Path::new(dir)),
        (Some("steam-key-make"), Some(dir)) => run_key(apikey::Task::Make, Path::new(dir)),
        (Some("steam-key-revoke"), Some(dir)) => run_key(apikey::Task::Revoke, Path::new(dir)),
        (Some("post-gog"), Some(dir)) => run_post(post::Store::Gog, Path::new(dir)),
        (Some("steam-forget"), Some(_)) => forget(Site::Steam),
        (Some("gog-forget"), Some(_)) => forget(Site::Gog),
        (Some("epic-forget"), Some(_)) => forget(Site::Epic),
        // Amazon's window keeps nothing (see `with_incognito`).
        (Some("amazon-forget"), Some(_)) => std::process::exit(0),
        _ => {
            eprintln!("usage: steam|steam-refresh|steam-key-read|steam-key-make|steam-key-revoke|gog|epic|amazon|post-steam|post-gog|steam-forget|gog-forget|epic-forget|amazon-forget --data-dir <dir>");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amazons_window_asks_as_nile_does_and_takes_only_its_own_answer() {
        // (The secret and its proof are RFC 7636's own example.)
        let ask = AmazonAsk { serial: "0A".into(), verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into() };
        let start = ask.start();
        assert!(start.ends_with("code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"), "{start}");
        assert!(start.contains("client_id=device%3A3041234132554d56484f58375550345637&"), "{start}");
        assert!(!start.contains(' ') && !start.contains(&ask.verifier) && amazon_may_visit(&start));
        let done = "https://www.amazon.com/?openid.mode=id_res&openid.oa2.authorization_code=ANabcdEFGH&openid.ns=x#y";
        let said: serde_json::Value = serde_json::from_str(&ask.result(done).unwrap()).unwrap();
        assert_eq!((said["code"].as_str(), said["serial"].as_str()), (Some("ANabcdEFGH"), Some("0A")));
        for no in [
            &start,
            "https://www.amazon.com/",
            "https://www.amazon.com.example.org/?openid.oa2.authorization_code=ANabcdEFGH",
            "https://example.org/?https://www.amazon.com/?openid.oa2.authorization_code=ANabcdEFGH",
            "https://www.amazon.com/?openid.oa2.authorization_code=--config%20x",
        ] {
            assert_eq!(ask.result(no), None, "{no}");
        }
        assert!(amazon_may_visit("https://opfcaptcha.amazon.com/x") && !amazon_may_visit("https://notamazon.com/"));
        let (one, other) = (AmazonAsk::new().unwrap(), AmazonAsk::new().unwrap());
        assert!(one != other && one.serial.len() == 32 && one.verifier.len() == 64);
    }

    #[test]
    fn epics_window_stays_with_epic_and_its_code_comes_from_its_last_page_alone() {
        for ok in [
            EPIC_START,
            "https://talon-service-prod.ecosec.on.epicgames.com/v1/init",
            "https://newassets.hcaptcha.com/captcha/v1/x",
            "about:srcdoc",
        ] {
            assert!(epic_may_visit(ok), "{ok}");
        }
        for no in [
            "http://www.epicgames.com/",
            "https://www.epicgames.com.example.org/",
            "https://notepicgames.com/",
            "https://challenges.cloudflare.com/elsewhere",
            "https://accounts.google.com/",
        ] {
            assert!(!epic_may_visit(no), "{no}");
        }
        let page = "https://www.epicgames.com/id/api/redirect?clientId=x&responseType=code";
        let said =
            r#"{"warning":"Do not share this code","authorizationCode":"0123456789abcdef0123456789abcdef","sid":null}"#;
        let line = r#"{"code":"0123456789abcdef0123456789abcdef"}"#;
        assert_eq!(epic_result(page, said).as_deref(), Some(line));
        assert_eq!(epic_result("https://www.epicgames.com/id/login?x", said), None);
        assert_eq!(epic_result("https://www.epicgames.com.example.org/id/api/redirect?", said), None);
        assert_eq!(epic_result(page, r#"{"authorizationCode":null}"#), None);
        assert_eq!(epic_result(page, r#"{"authorizationCode":"--help"}"#), None);
    }

    #[test]
    fn the_window_only_goes_to_steam() {
        for ok in [
            STEAM_START,
            "https://store.steampowered.com/",
            "https://login.steampowered.com/jwt/finalizelogin",
            "https://steamcommunity.com/login/settoken",
            "https://help.steampowered.com/en/wizard/HelpWithLogin",
            "https://www.google.com/recaptcha/enterprise/anchor?k=x",
            "about:blank",
        ] {
            assert!(steam_may_visit(ok), "{ok}");
        }
        for no in [
            "http://store.steampowered.com/",
            "https://steampowered.com.example.org/login",
            "https://evilsteampowered.com/",
            "https://store.steampowered.com@example.org/",
            "https://www.google.com/search?q=steam",
            "https://example.org/?https://store.steampowered.com/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "steam://run/440",
        ] {
            assert!(!steam_may_visit(no), "{no}");
        }
    }

    #[test]
    fn each_store_keeps_its_cookies_in_a_place_of_its_own() {
        assert_ne!(Site::Steam.kept_at(), Site::Gog.kept_at());
        assert!(![Site::Steam.kept_at(), Site::Gog.kept_at()].contains(&Site::Epic.kept_at()));
    }

    #[test]
    fn what_gogs_window_was_let_through_for_steams_is_not() {
        for no in ["about:srcdoc", "https://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/g/turnstile/"] {
            assert!(gog_may_visit(no) && !steam_may_visit(no), "{no}");
        }
    }

    #[test]
    fn the_gog_window_only_goes_to_gog_and_hands_over_only_the_code() {
        for ok in [
            GOG_START,
            "https://login.gog.com/login",
            "https://www.gog.com/",
            "https://www.recaptcha.net/recaptcha/api2/anchor",
            "https://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/g/turnstile/if/ov2/av0/rcv/x/0x4AAA/auto/",
            "about:srcdoc",
        ] {
            assert!(gog_may_visit(ok), "{ok}");
        }
        for no in [
            "http://login.gog.com/",
            "https://gog.com.example.org/",
            "https://evilgog.com/",
            "https://login.gog.com@example.org/",
            "https://cloudflare.com/",
            "https://challenges.cloudflare.com/",
            "https://challenges.cloudflare.com/somewhere/else",
            "http://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/g/turnstile/",
            "https://challenges.cloudflare.com@example.org/cdn-cgi/challenge-platform/",
            "about:srcdoc#x",
            "about:srcdoc?x",
            "about:config",
            "blob:https://example.org/1",
            "https://challenges.cloudflare.com.example.org/",
        ] {
            assert!(!gog_may_visit(no), "{no}");
        }
        assert_eq!(
            gog_result("https://embed.gog.com/on_login_success?origin=client&code=Abc_123-xyz").unwrap(),
            r#"{"code":"Abc_123-xyz"}"#
        );
        assert!(gog_result("https://embed.gog.com/on_login_success?origin=client").is_none(), "no code");
        assert!(gog_result("https://embed.gog.com.example.org/on_login_success?code=Abc_123-xyz").is_none());
        assert!(gog_result("https://example.org/?https://embed.gog.com/on_login_success?code=Abc_123-xyz").is_none());
        assert!(gog_result("https://embed.gog.com/on_login_success?code=a%22b%3Cscript%3E").is_none(), "nothing odd");
    }

    #[test]
    fn only_the_stores_own_page_is_believed_and_only_for_ids() {
        let page = "https://store.steampowered.com/";
        let said = r#"{"steamid":"76561198000000001","owned":[440,570,"x",-1,99999999999],"cookie":"secret"}"#;
        assert_eq!(steam_result(page, said).unwrap(), r#"{"owned":[440,570],"steamid":"76561198000000001"}"#);
        // With how long each was played: rows of three plain numbers, and no others.
        let timed = r#"{"steamid":"76561198000000001","owned":[440],"played":[[440,125,1700000000],[570,"x",1],[1,2],[99999999999,1,1],"no"],"extra":1}"#;
        assert_eq!(
            steam_result(page, timed).unwrap(),
            r#"{"owned":[440],"played":[[440,125,1700000000]],"steamid":"76561198000000001"}"#
        );
        // With the wishlist: plain ids only, and only where the page said one.
        let wished = r#"{"steamid":"76561198000000001","owned":[],"wishlist":[620,"x",-2,10]}"#;
        assert_eq!(
            steam_result(page, wished).unwrap(),
            r#"{"owned":[],"steamid":"76561198000000001","wishlist":[620,10]}"#
        );
        assert!(!steam_result(page, said).unwrap().contains("wishlist"));
        // "Nobody is signed in" is taken from the store's own page only, and is no list.
        assert!(nobody_signed_in(page, r#"{"nobody":true}"#) && steam_result(page, r#"{"nobody":true}"#).is_none());
        assert!(!nobody_signed_in("https://steamcommunity.com/", r#"{"nobody":true}"#));
        assert!(!nobody_signed_in(page, r#"{"nobody":"yes"}"#) && !nobody_signed_in(page, said));
        assert!(steam_result("https://steamcommunity.com/", said).is_none(), "another site's word is not taken");
        assert!(steam_result("https://store.steampowered.com.example.org/", said).is_none());
        assert!(steam_result(page, r#"{"steamid":"abc","owned":[]}"#).is_none());
        assert!(steam_result(page, r#"{"steamid":"76561198000000001"}"#).is_none());
        assert!(steam_result(page, "not json").is_none());
    }

    #[test]
    fn hours_are_taken_from_the_accounts_games_page_only() {
        let rows = r#"{"played":[[440,125,1700000000],[570,"x",1],[1,2]],"cookie":"secret"}"#;
        for page in [
            "https://steamcommunity.com/profiles/76561198000000001/games/?tab=all&l=english",
            "https://steamcommunity.com/id/someone/games/",
            "https://steamcommunity.com/id/someone/games",
        ] {
            assert_eq!(steam_played(page, rows), Some(vec![[440, 125, 1_700_000_000]]), "{page}");
        }
        for page in [
            "https://steamcommunity.com/id/someone/",
            "https://steamcommunity.com/id/someone/games/extra",
            "https://steamcommunity.com/games/",
            "https://store.steampowered.com/id/someone/games/",
            "https://steamcommunity.com.example.org/id/someone/games/",
            "http://steamcommunity.com/id/someone/games/",
        ] {
            assert_eq!(steam_played(page, rows), None, "{page}");
        }
        let games = "https://steamcommunity.com/id/someone/games/";
        assert_eq!(steam_played(games, r#"{"owned":[440]}"#), None, "no hours, no word");
        assert_eq!(steam_played(games, r#"{"played":[]}"#), Some(Vec::new()), "none played is an answer");
        // Put into the store's line, which is otherwise as it was.
        let line = r#"{"owned":[440],"steamid":"76561198000000001"}"#;
        assert_eq!(
            with_played(line, &[[440, 125, 1_700_000_000]]),
            r#"{"owned":[440],"played":[[440,125,1700000000]],"steamid":"76561198000000001"}"#
        );
        assert_eq!(with_played(line, &[]), line);
        assert!(steam_games_page("76561198000000001")
            .starts_with("https://steamcommunity.com/profiles/76561198000000001/games/"));
        let script = played_script("76561198000000001").unwrap();
        assert!(
            script.contains("(76561198000000001|39734273)") && !script.contains("://"),
            "this account's, sent nowhere"
        );
        for odd in ["7656119800000000", "abc", "76561198000000001'", "00000000000000001"] {
            assert!(played_script(odd).is_none(), "{odd}");
        }
    }
}
