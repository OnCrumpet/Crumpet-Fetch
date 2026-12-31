//! The only place that touches the network. Sources talk to the [`Http`] trait, so tests
//! and the demo mode can swap in canned responses.

// Built without the network (as for a phone, or a client that only looks things up),
// the pieces only the real client uses are still here, unused.
#![cfg_attr(not(feature = "net"), allow(dead_code))]

use crate::error::{Error, Result};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
#[cfg(feature = "net")]
use ureq::unversioned::{
    resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
    transport::DefaultConnector,
};

/// How much of a source's request allowance is left, as the source last reported it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quota {
    pub remaining: u64,
    pub limit: u64,
    /// Unix time at which the allowance refills.
    pub resets_at: u64,
}

impl Quota {
    /// "42 of 60 GitHub requests left; refills in 23 minutes".
    pub fn describe(&self, now_unix: u64) -> String {
        let minutes = self.resets_at.saturating_sub(now_unix).div_ceil(60);
        let refill = match minutes {
            0 => "refills now".to_string(),
            1 => "refills in 1 minute".to_string(),
            m => format!("refills in {m} minutes"),
        };
        format!("{} of {} GitHub requests left; {refill}", self.remaining, self.limit)
    }
}

/// A file fetched with a person's key: its bytes, and the answer's headers asked for.
pub type Fetched = (Vec<u8>, Vec<(String, String)>);

pub trait Http: Send + Sync {
    /// GET a text (JSON) resource.
    fn get(&self, url: &str) -> Result<String>;

    /// GET a page, and say where it really came from: the address after any
    /// redirects, which is what the addresses inside the page are relative to.
    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        Ok((self.get(url)?, url.to_string()))
    }

    /// Where an address leads once its redirects are followed, without fetching what
    /// is there. For finding out what a "latest" link currently points at.
    fn lands_at(&self, url: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot follow {url}"))) // (not shown)
    }

    /// GET a page over https for somebody nobody has checked, and say where it came from.
    /// Each address on the way there is shown to `fits` before anything is asked of it: a
    /// website may lead on to the person's own network, where being asked is enough to
    /// change something. Nothing of the person's (a sign-in) goes along.
    ///
    /// [This one, for what has no redirects of its own to follow, looks at both ends.]
    fn get_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<(String, String)> {
        fitting(url, fits)?;
        let (text, landed) = self.get_landed(url)?;
        fitting(&landed, fits)?;
        Ok((text, landed))
    }

    /// The same for [`Http::lands_at`].
    fn lands_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<String> {
        fitting(url, fits)?;
        let landed = self.lands_at(url)?;
        fitting(&landed, fits)?;
        Ok(landed)
    }

    /// The same past any cache, as bytes, and at most `max` of them.
    fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, max: u64) -> Result<Vec<u8>> {
        let _ = max;
        Ok(self.get_only(url, fits)?.0.into_bytes())
    }

    /// GET something to be read as it comes, for as long as that takes: a radio station, which
    /// has no end, or an episode, from byte `from` on where the server gives parts. For an
    /// address a stranger wrote down: each on the way is shown to `fits` first, as in
    /// [`Http::get_only`]. `plain`: the person has agreed to plain http for this.
    fn listen(
        &self,
        url: &str,
        _fits: &dyn Fn(&str) -> bool,
        _from: u64,
        _plain: bool,
    ) -> Result<crate::listen::stream::Heard> {
        Err(Error::Unsupported(format!("cannot listen to {url}"))) // (not shown)
    }

    /// Does anything answer at this address, without asking it for something? Where a stranger's
    /// address has no https, that tells one that only has plain http from no connection at all.
    fn is_there(&self, _url: &str) -> bool {
        true
    }

    /// Stream a file to `dest`, reporting `(bytes so far, total if known)`. The callback
    /// returns `false` to cancel; the partial file is removed and `Error::Cancelled` returned.
    /// Returns the SHA-256 of what was written, as lowercase hex.
    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String>;

    /// The same, for what can be fetched again at any time (a picture for the cache):
    /// not waited for to be on the disk itself, which costs a slow disk (a TV box's, a
    /// hard drive) more than the picture does. If the power goes just then, the file may be
    /// left empty: whoever reads it back takes such a one for none.
    fn download_for_cache(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.download(url, dest, progress)
    }

    /// The same, for a download the person may pause and pick up again: what has come
    /// is kept beside `dest` (see [`resume_file`]) when it stops, for whatever reason,
    /// and the next download to `dest` asks only for the rest. (Throwing that away, on
    /// a cancel, is the caller's.) Where resuming is not built, an ordinary download.
    fn download_resuming(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.download(url, dest, progress)
    }

    /// POST a JSON body and return the text answer. Only for sources whose search is a
    /// POST (Flathub); nothing here changes anything on the server.
    fn post_json(&self, url: &str, _body: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}"))) // (not shown)
    }

    /// POST a form and return the JSON answer. Never cached: used for signing in, where
    /// the same question gets a different answer once the person has approved.
    fn post_form(&self, url: &str, _body: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}"))) // (not shown)
    }

    /// The same for a sign-in that answers "not yet" as a refusal, as the standard has
    /// it (RFC 6749, 5.2): the answer to a refused form is returned too, where it is
    /// JSON.
    fn ask_form(&self, url: &str, body: &str) -> Result<String> {
        self.post_form(url, body)
    }

    /// GET something that must not be kept: the address carries a key, or the answer
    /// is one person's. Never cached, and never written anywhere.
    fn get_private(&self, url: &str) -> Result<String> {
        let _ = url;
        Err(Error::Unsupported("cannot send that request".into())) // (not shown)
    }

    /// GET one person's file, showing a key for their account: its bytes (at most
    /// `most` of them) and the answer's headers named in `wanted`, by lower-case name.
    /// Never cached, and neither the key nor the file is written anywhere.
    fn get_signed_bytes(
        &self,
        url: &str,
        _authorization: &str,
        _wanted: &[&str],
        _most: u64,
    ) -> Result<crate::http::Fetched> {
        Err(Error::Unsupported(format!("cannot send a request to {url}"))) // (not shown)
    }

    /// PUT one person's file, showing a key for their account, with these headers.
    fn put_signed(&self, url: &str, _authorization: &str, _headers: &[(&str, &str)], _body: &[u8]) -> Result<()> {
        Err(Error::Unsupported(format!("cannot send a request to {url}"))) // (not shown)
    }

    /// Send something under one person's account at their word (a report they
    /// asked to have filed, the time they played a game where they let the store
    /// tell it), showing a key for it. Never cached, and neither the key
    /// nor the answer is written anywhere.
    fn post_signed(&self, url: &str, _authorization: &str, _body: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}"))) // (not shown)
    }

    /// GET one person's data, showing a key for their account. Never cached, and
    /// neither the key nor the answer is written anywhere.
    fn get_signed(&self, url: &str, _authorization: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}"))) // (not shown)
    }

    /// Where an address leads when it is shown a key for one person's account. The key goes
    /// to that address alone: what it leads to is not asked for, and so is never shown it.
    /// Never cached, and neither the key nor the answer is written anywhere.
    fn signed_leads_to(&self, url: &str, _authorization: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}"))) // (not shown)
    }

    /// Speak to a program the person runs themselves and signs in to (their torrent
    /// client): send a form, with the session's cookie once there is one. Answers
    /// with what it said, and the cookie it handed out, if it did. Never cached,
    /// and only ever sent to the address the person gave for that program.
    fn talk(&self, url: &str, _form: &str, _cookie: &str) -> Result<(String, Option<String>)> {
        Err(Error::Unsupported(format!("cannot send a request to {url}"))) // (not shown)
    }

    /// Ask a server app the person runs at home something, or tell it something (JSON):
    /// its status and what it answered. Never cached, and only ever sent to an address on
    /// the person's own device or network.
    fn speak(&self, url: &str, _tell: Option<&str>) -> Result<(u16, String)> {
        Err(Error::Unsupported(format!("cannot send a request to {url}"))) // (not shown)
    }

    /// POST JSON that changes something at the other end (a review someone wrote).
    /// Never cached and never repeated. What the server says is returned even when it
    /// refuses, since its answer says why.
    fn submit_json(&self, url: &str, _body: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}"))) // (not shown)
    }

    /// GitHub's request allowance as of the last API response, if any was seen.
    fn quota(&self) -> Option<Quota> {
        None
    }

    /// From now on, do not ask GitHub once only a third of its allowance is left.
    fn leave_a_third(&self) {}

    /// The stores that said to stop asking for a while, and until when: GitHub when
    /// its allowance is used up, any other that answered 429.
    fn spent(&self) -> Vec<Spent> {
        Vec::new()
    }

    /// Whether GitHub is asked with the person's sign-in (a token), so that its
    /// GraphQL interface can be used: it answers no one without one.
    fn github_signed_in(&self) -> bool {
        false
    }

    /// A file (a picture), only if it is not the version `etag` or `modified` names:
    /// `Ok(None)` where the server says it is unchanged (304), which costs it next to
    /// nothing. At most `max_bytes`. Never cached here: the caller keeps the file.
    fn get_if_changed(
        &self,
        url: &str,
        _etag: Option<&str>,
        _modified: Option<&str>,
        _max_bytes: u64,
    ) -> Result<Option<Changed>> {
        Err(Error::Unsupported(format!("cannot ask again for {url}"))) // (not shown)
    }

    /// Part of a file: `length` bytes from `from`. An error where the server gives no
    /// parts (it would send the whole file). Never cached.
    fn get_range(&self, url: &str, _from: u64, _length: u64) -> Result<Vec<u8>> {
        Err(Error::Unsupported(format!("cannot ask for part of {url}"))) // (not shown)
    }

    /// Is a fresh answer for this address kept already, so that asking costs no
    /// request? (Only a cache knows.)
    fn fresh(&self, _url: &str) -> bool {
        false
    }

    /// Is what is kept for this address an old answer? Said just after asking, it means
    /// that nothing newer came and the old one was given. (Only a cache knows.)
    fn stale(&self, _url: &str) -> bool {
        false
    }

    /// The answer that is kept for this address, however old, without asking. (Only a
    /// cache has one.)
    fn kept(&self, _url: &str) -> Option<String> {
        None
    }
}

/// An address that is asked only if it fits (see [`Http::get_only`]).
pub(crate) fn fitting(url: &str, fits: &dyn Fn(&str) -> bool) -> Result<()> {
    match fits(url) {
        true => Ok(()),
        false => {
            let start: String = url.chars().take(120).collect();
            Err(crate::told::Told::new("This leads to an address that a plugin may not use.")
                .detail(format!("{start} is not on a website over https, or is where you are signed in."))
                .into())
        }
    }
}

/// What the answer of [`Http::get_only`] is kept under, for [`Http::stale`]. (Apart from
/// that of `get`, which may have come from anywhere.)
pub(crate) fn only(url: &str) -> String {
    format!("only\n{url}")
}

/// The same for [`Http::lands_only`].
pub(crate) fn only_lands_at(url: &str) -> String {
    format!("only lands at\n{url}")
}

/// Asks what is there now, past the cache of answers: for whoever has just published
/// something and wants to see it checked.
pub struct Now(pub std::sync::Arc<dyn Http>);

impl Http for Now {
    fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, max: u64) -> Result<Vec<u8>> {
        self.0.get_only_now(url, fits, max)
    }

    fn get(&self, url: &str) -> Result<String> {
        match self.0.get_if_changed(url, None, None, 64 << 20) {
            Ok(Some(answer)) => {
                String::from_utf8(answer.bytes).map_err(|_| Error::Parse(format!("{url} is not text.")))
            }
            Ok(None) | Err(Error::Unsupported(_)) => self.0.get(url),
            Err(Error::Status { code: 404, .. }) => Err(Error::NotFound(format!("Nothing was found at {url}"))),
            Err(e) => Err(e),
        }
    }

    // (Each step of the way is looked at by the connection itself, or not at all.)
    fn get_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<(String, String)> {
        self.0.get_only(url, fits)
    }

    fn lands_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<String> {
        self.0.lands_only(url, fits)
    }

    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.0.download(url, dest, progress)
    }
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn is_local_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        std::net::IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            // Unique local (fc00::/7) and link-local (fe80::/10).
            v6.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

/// Does a name that leads here lead to the person's own device or network, or to nowhere on
/// the internet? The same as [`is_local_ip`], and what no website has: "this device"
/// (`0.0.0.0`), many at once, and what a provider or a private network such as Tailscale
/// gives to those within it (100.64.0.0/10).
#[cfg(feature = "net")]
fn is_at_home(ip: std::net::IpAddr) -> bool {
    let ip = match ip.to_canonical() {
        // (An address of the old kind may be written within one of the new: as it is, or for
        // a router that takes it out again, 64:ff9b::/96 and 2002::/16.)
        std::net::IpAddr::V6(v6) => match v6.segments() {
            [0x64, 0xff9b, 0, 0, 0, 0, a, b] | [0x2002, a, b, ..] => v4_of(a, b),
            [0, 0, 0, 0, 0, 0, a, b] if a != 0 => v4_of(a, b),
            _ => std::net::IpAddr::V6(v6),
        },
        v4 => v4,
    };
    let within = match ip {
        std::net::IpAddr::V4(v4) => v4.is_broadcast() || (v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64),
        // (fec0::/10, which was once for within a house.)
        std::net::IpAddr::V6(v6) => v6.segments()[0] & 0xffc0 == 0xfec0,
    };
    is_local_ip(ip) || ip.is_unspecified() || ip.is_multicast() || within
}

#[cfg(feature = "net")]
fn v4_of(high: u16, low: u16) -> std::net::IpAddr {
    let ([a, b], [c, d]) = (high.to_be_bytes(), low.to_be_bytes());
    std::net::Ipv4Addr::new(a, b, c, d).into()
}

/// Looks up names, and passes over the addresses that are on the person's own network: a
/// stranger's name may lead there, where being asked is enough to change something. (What is
/// written as a number has been looked at before it is asked.)
#[cfg(feature = "net")]
#[derive(Debug, Default)]
struct Outside(DefaultResolver);

#[cfg(feature = "net")]
impl Resolver for Outside {
    fn resolve(
        &self,
        url: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(url, config, timeout)?;
        let host = url.host().unwrap_or_default().trim_matches(['[', ']']);
        if host.parse::<std::net::IpAddr>().is_ok() {
            return Ok(found);
        }
        let mut outside = self.empty();
        found.iter().filter(|at| !is_at_home(at.ip())).for_each(|at| outside.push(*at));
        match outside.is_empty() {
            true => Err(ureq::Error::HostNotFound),
            false => Ok(outside),
        }
    }
}

/// Whether an address is on the person's own device or network: `localhost`, a
/// private or link-local IP address, a name with no dot (`nas`), or one under
/// `.local`, `.lan`, `.internal` or `.home.arpa`. Only such addresses are asked over
/// plain http.
pub fn is_local(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    // [::1]:8080, or 192.168.1.2:8080, or nas:8080.
    let host = match authority.strip_prefix('[') {
        Some(inside) => inside.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    }
    .trim_end_matches('.')
    .to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return is_local_ip(ip);
    }
    host == "localhost"
        || !host.contains('.')
        || [".localhost", ".local", ".lan", ".internal", ".home.arpa"].iter().any(|end| host.ends_with(end))
    // (not shown)
}

/// Addresses the person said may be fetched over plain http although they are on
/// the internet, after being told what that means, for as long as Crumpet Market runs. An
/// https address here may also be led on to plain http.
static PLAIN_HTTP_ALLOWED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Let `url` be fetched over plain http, the person having said so.
pub fn allow_plain_http(url: &str) {
    let mut allowed = PLAIN_HTTP_ALLOWED.lock().unwrap_or_else(|e| e.into_inner());
    if !allowed.iter().any(|known| known == url) {
        allowed.push(url.to_string());
    }
}

fn plain_http_allowed(url: &str) -> bool {
    PLAIN_HTTP_ALLOWED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|known| known == url)
}

/// What `NO_PROXY` (or `no_proxy`) lists, as lowercase entries: `*`, or hosts and
/// domains (`example.com`, `.example.com`), with any port left off.
pub fn no_proxy_from_env() -> Vec<String> {
    let said = std::env::var("NO_PROXY").or_else(|_| std::env::var("no_proxy")).unwrap_or_default();
    no_proxy_list(&said)
}

fn no_proxy_list(said: &str) -> Vec<String> {
    said.split([',', ' '])
        .map(|entry| entry.trim().trim_start_matches("*.").trim_start_matches('.').to_ascii_lowercase())
        .map(|entry| match entry.strip_prefix('[') {
            Some(inside) => inside.split(']').next().unwrap_or("").to_string(),
            None if entry.matches(':').count() == 1 => entry.split(':').next().unwrap_or("").to_string(),
            None => entry,
        })
        .filter(|entry| !entry.is_empty())
        .collect()
}

/// Is `url`'s host one that `NO_PROXY` says to reach without the proxy: itself, or
/// within a domain listed? [Address ranges (`10.0.0.0/8`) are not read: private
/// addresses are never sent to the proxy anyway.]
fn bypasses_proxy(no_proxy: &[String], url: &str) -> bool {
    let host = host_of(url);
    let host = match host.strip_prefix('[') {
        Some(inside) => inside.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    }
    .to_ascii_lowercase();
    no_proxy.iter().any(|entry| entry == "*" || host == *entry || host.ends_with(&format!(".{entry}")))
}

/// Real HTTP over rustls.
#[cfg(feature = "net")]
pub struct NetHttp {
    /// For everything on the internet: https only, redirects included.
    agent: ureq::Agent,
    /// The same, but it stops at a redirect and shows it instead of following.
    stopping: ureq::Agent,
    /// For devices on the person's own network (their qBittorrent, Prowlarr, a list
    /// on their NAS), which often have no certificate: plain http allowed.
    local: ureq::Agent,
    /// The same, stopping at a redirect.
    local_stopping: ureq::Agent,
    /// For a host the person's `NO_PROXY` names: https only, without the proxy.
    direct: ureq::Agent,
    direct_stopping: ureq::Agent,
    /// For an address on the internet the person said may be fetched over plain
    /// http (see `allow_plain_http`): through the proxy, if there is one.
    plain: ureq::Agent,
    plain_stopping: ureq::Agent,
    /// For a stranger's address that is asked over plain http (see [`Http::listen`]): never
    /// one on the person's own network, whatever its name leads to.
    outside: ureq::Agent,
    outside_direct: ureq::Agent,
    /// The environment names a proxy.
    has_proxy: bool,
    /// What `NO_PROXY` says not to send through the proxy, as it was at start.
    no_proxy: Vec<String>,
    github_token: Option<String>,
    /// Requests to URLs starting with this get GitHub's headers and the token.
    github_api: String,
    quota: std::sync::Mutex<Option<Quota>>,
    /// The same for its searches, which it counts apart (see `quota_for`).
    search_quota: std::sync::Mutex<Option<Quota>>,
    /// The last third of both is left alone (see [`Http::leave_a_third`]).
    leaves_a_third: std::sync::atomic::AtomicBool,
    /// When GitHub was last asked how much is left (see `learn_allowance`).
    allowance_asked: std::sync::Mutex<Option<std::time::Instant>>,
    /// Other stores that answered "too many requests", and until when to leave them.
    held: std::sync::Mutex<Vec<Spent>>,
}

pub const GITHUB_API: &str = "https://api.github.com";

/// Where GitHub's API is asked: GitHub's own, unless `CRUMPET_GITHUB_API` names a
/// stand-in (for trying the store against one, such as one that says the hour's
/// allowance is used up).
pub fn github_api() -> String {
    std::env::var("CRUMPET_GITHUB_API")
        .ok()
        .filter(|api| !api.trim().is_empty())
        .unwrap_or_else(|| GITHUB_API.to_string())
}

/// A file asked for again and found changed: what it is now, and what tells this
/// version of it from the next (its `ETag` and `Last-Modified`, where the server
/// gives them).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Changed {
    pub bytes: Vec<u8>,
    pub etag: Option<String>,
    pub modified: Option<String>,
}

#[cfg(feature = "net")]
fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A store that said to stop asking for a while (its allowance used up, or "too many
/// requests"), and until when (Unix time).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spent {
    /// Its name, as the store says it ("GitHub", "Flathub").
    pub source: String,
    pub until: u64,
}

/// The name of the store behind an address, where it is one the store knows.
pub(crate) fn store_at(url: &str) -> String {
    let host = url.split("://").nth(1).unwrap_or(url).split(['/', ':', '?']).next().unwrap_or_default();
    const KNOWN: [(&str, &str); 11] = [
        ("flathub.org", "Flathub"),
        ("steampowered.com", "Steam"),
        ("gog.com", "GOG"),
        ("snapcraft.io", "Snap Store"),
        ("open-store.io", "OpenStore"),
        ("f-droid.org", "F-Droid"),
        ("codeberg.org", "Codeberg"),
        ("gitlab.com", "GitLab"),
        ("protondb.com", "ProtonDB"),
        ("huggingface.co", "Hugging Face"),
        ("githubusercontent.com", "GitHub"),
    ];
    KNOWN
        .iter()
        .find(|(domain, _)| host == *domain || host.ends_with(&format!(".{domain}")))
        .map_or_else(|| host.to_string(), |(_, name)| name.to_string())
}

/// What every request says it is: the program and where it is made, never anything
/// of the person's. Wikimedia's and Repology's rules ask a client to name itself with a
/// way to reach its makers; a website is enough, so no one's name or address is sent.
pub const CLIENT: &str =
    concat!("crumpet-fetch/", env!("CARGO_PKG_VERSION"), " (+https://github.com/OnCrumpet/Crumpet-Fetch)"); // (not shown)

/// The longest one request for an answer (not a download) may take in all.
pub const ANSWER_DEADLINE: Duration = Duration::from_secs(if cfg!(test) { 4 } else { 45 });
/// The same for an answer that may be large (a list of apps of many megabytes), so that a
/// slow connection has time for it, and a server that trickles is not waited for all day.
const LARGE_DEADLINE: Duration = Duration::from_secs(if cfg!(test) { 4 } else { 5 * 60 });
/// From how many bytes on one counts as large.
const LARGE: u64 = 4 << 20;
/// How long a part of a file may take in all (see [`Http::get_range`]).
const RANGE_DEADLINE: Duration = Duration::from_secs(10);

#[cfg(feature = "net")]
impl NetHttp {
    /// `github_token` raises GitHub's limit from 60 requests/hour per IP to 5,000/hour.
    pub fn new(github_token: Option<String>) -> NetHttp {
        NetHttp::with_options(github_token, &github_api(), true)
    }

    /// For tests and unusual setups: a different API host (GitHub Enterprise, a local
    /// test server) and whether to honour the proxy environment variables.
    pub fn with_options(github_token: Option<String>, github_api: &str, proxy_from_env: bool) -> NetHttp {
        // Each agent: whether through the proxy the environment names, whether only
        // https, and whether redirects are followed.
        let config = |proxy: bool, https_only: bool, follow: bool| {
            ureq::Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(15)))
                // A server that goes quiet for this long, mid-answer or mid-download,
                // has stalled: the request fails rather than waiting for ever.
                .timeout_per_read(Some(Duration::from_secs(30)))
                .proxy(if proxy && proxy_from_env { ureq::Proxy::try_from_env() } else { None })
                .user_agent(CLIENT)
                .https_only(https_only)
                .max_redirects(if follow { 10 } else { 0 })
                // A refusal's headers say why (GitHub's allowance), so every answer
                // comes back as an answer, and `status_of` sorts them.
                .http_status_as_error(false)
                .build()
        };
        let make = |proxy, https_only, follow| config(proxy, https_only, follow).new_agent();
        let outside = |proxy: bool| {
            let config = config(proxy, false, false);
            match config.proxy() {
                // (The one address looked up is then the proxy's own.)
                Some(_) => config.new_agent(),
                None => ureq::Agent::with_parts(config, DefaultConnector::default(), Outside::default()),
            }
        };
        // The person's own devices are never reached through a proxy: it is out on
        // the internet, and they are not.
        NetHttp {
            agent: make(true, true, true),
            stopping: make(true, true, false),
            // [A device on the network that redirects elsewhere over http is followed:
            // not seen done by any such program.]
            local: make(false, false, true),
            local_stopping: make(false, false, false),
            direct: make(false, true, true),
            direct_stopping: make(false, true, false),
            plain: make(true, false, true),
            plain_stopping: make(true, false, false),
            outside: outside(true),
            outside_direct: outside(false),
            has_proxy: proxy_from_env && ureq::Proxy::try_from_env().is_some(),
            no_proxy: no_proxy_from_env(),
            github_token: github_token.filter(|t| !t.trim().is_empty()),
            github_api: format!("{}/", github_api.trim_end_matches('/')),
            quota: std::sync::Mutex::new(None),
            search_quota: std::sync::Mutex::new(None),
            leaves_a_third: Default::default(),
            allowance_asked: Default::default(),
            held: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// Plain http only to the person's own devices; anything else over it is
    /// refused (by `https_only`), since anyone on the way could change what comes.
    fn agent_for(&self, url: &str) -> &ureq::Agent {
        self.agents_for(url).0
    }

    fn stopping_for(&self, url: &str) -> &ureq::Agent {
        self.agents_for(url).1
    }

    /// Which agents ask `url`, following redirects and stopping at them.
    fn agents_for(&self, url: &str) -> (&ureq::Agent, &ureq::Agent) {
        let bypass = is_local(url) || bypasses_proxy(&self.no_proxy, url);
        match (plain_http_allowed(url) || (url.starts_with("http://") && is_local(url)), bypass) {
            (true, true) => (&self.local, &self.local_stopping),
            (true, false) => (&self.plain, &self.plain_stopping),
            (false, true) => (&self.direct, &self.direct_stopping),
            (false, false) => (&self.agent, &self.stopping),
        }
    }

    fn request(&self, url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        let mut req = self.agent_for(url).get(url);
        // The Snap Store asks every client which kind of device it is; 16 is "any".
        if url.starts_with("https://api.snapcraft.io/") {
            req = req.header("Snap-Device-Series", "16");
        }
        if url.starts_with(&self.github_api) {
            req = req.header("Accept", "application/vnd.github+json").header("X-GitHub-Api-Version", "2022-11-28");
            // The token is only ever sent to the API host, never to download redirects
            // or other sources.
            if let Some(token) = &self.github_token {
                req = req.header("Authorization", &format!("Bearer {token}"));
            }
        }
        req
    }

    /// Remember the allowance GitHub reports with every API response.
    fn note_quota(&self, url: &str, resp: &Answer) {
        if !url.starts_with(&self.github_api) {
            return;
        }
        // The answer names the allowance it was taken from; the address says it too.
        let quota = match header(resp, "x-ratelimit-resource") {
            Some("core") => &self.quota,
            Some("search") => &self.search_quota,
            Some(_) => return,
            None => self.quota_for(url),
        };
        let number = |name: &str| header(resp, name).and_then(|v| v.trim().parse::<u64>().ok());
        if let (Some(remaining), Some(limit)) = (number("x-ratelimit-remaining"), number("x-ratelimit-limit")) {
            let resets_at = number("x-ratelimit-reset").unwrap_or(0);
            self.take_note(quota, Quota { remaining, limit, resets_at });
        }
    }

    /// What GitHub said is left. Where a third is to be left, never more than was already
    /// known within the same hour: of several asked at once, the first answer may come last.
    fn take_note(&self, quota: &std::sync::Mutex<Option<Quota>>, said: Quota) {
        let mut quota = quota.lock().unwrap();
        let same_hour = |known: &Quota| known.resets_at.abs_diff(said.resets_at) < 30;
        let least = quota.filter(|known| self.leaves_a_third() && same_hour(known));
        let remaining = least.map_or(said.remaining, |known| known.remaining.min(said.remaining));
        *quota = Some(Quota { remaining, ..said });
    }

    /// GitHub counts searches apart from everything else: ten a minute without a
    /// sign-in, beside the sixty an hour for the rest. One being used up says nothing
    /// of the other.
    fn quota_for(&self, url: &str) -> &std::sync::Mutex<Option<Quota>> {
        match self.is_github_search(url) {
            true => &self.search_quota,
            false => &self.quota,
        }
    }

    fn is_github_search(&self, url: &str) -> bool {
        url.strip_prefix(&self.github_api).is_some_and(|path| path.starts_with("search/"))
        // (not shown)
    }

    /// Follow an address's redirects one at a time, each only if it `fits`, to what is
    /// there and where that is. All of it `within` this time.
    fn follow(&self, url: &str, fits: &dyn Fn(&str) -> bool, within: Duration) -> Result<(Answer, String)> {
        let until = std::time::Instant::now() + within;
        let mut here = url.to_string();
        for _ in 0..8 {
            fitting(&here, fits)?;
            let left = until.saturating_duration_since(std::time::Instant::now()).max(Duration::from_millis(1));
            let ask = || self.stopping_for(&here).get(&here).config().timeout_global(Some(left)).build().call();
            // (Once more where a kept connection was closed: see `call_trying`.)
            let asked = match ask() {
                Err(ureq::Error::Io(lost)) if hung_up(&lost) => ask(),
                other => other,
            };
            let answer = match asked {
                Ok(answer) if answer.status().as_u16() == 404 => {
                    return Err(Error::NotFound(format!("Nothing was found at {here}")))
                }
                Ok(answer) if answer.status().as_u16() >= 400 => {
                    return Err(Error::Status { code: answer.status().as_u16(), url: here })
                }
                Ok(answer) => answer,
                Err(e) => return Err(Error::Network(describe_transport_error(&here, &e))),
            };
            let next = match header(&answer, "location") {
                Some(next) if answer.status().is_redirection() => next.to_string(),
                _ => return Ok((answer, here)),
            };
            // A redirect may be written relative to the address that gave it.
            here = address_from(&here, &next)
                .ok_or_else(|| Error::Parse(format!("{here} redirects to something that is not an address")))?;
            // (not shown)
        }
        Err(Error::Network(format!("{url} redirects too many times"))) // (not shown)
    }

    /// The way to something to listen to: like [`NetHttp::follow`], but with no limit on how
    /// long the answer may take to be read, and over plain http where the person agreed.
    fn reach(&self, url: &str, fits: &dyn Fn(&str) -> bool, from: u64, plain: bool) -> Result<(Answer, String)> {
        let mut here = url.to_string();
        // Where the last one led on to plain http: over https it is asked first, and where
        // that comes to nothing, the person is.
        let mut only_plain: Option<String> = None;
        for _ in 0..8 {
            fitting(&here, fits)?;
            let agent = match plain && !bypasses_proxy(&self.no_proxy, &here) {
                true => &self.outside,
                false if plain => &self.outside_direct,
                false => self.stopping_for(&here),
            };
            let ask = || {
                // (Only the way there is timed; each read has the agent's own limit.)
                let mut request = agent
                    .get(&here)
                    .config()
                    .timeout_recv_response(Some(Duration::from_secs(15)))
                    .build()
                    .header("Accept-Encoding", "identity")
                    // A station says what it is playing only to those who ask.
                    .header("Icy-MetaData", "1");
                if from > 0 {
                    request = request.header("Range", &format!("bytes={from}-"));
                }
                request.call()
            };
            let asked = match ask() {
                Err(ureq::Error::Io(lost)) if hung_up(&lost) => ask(),
                other => other,
            };
            let ask_first = |url: String| {
                let host = host_of(&url);
                Error::PlainHttp { url, host }
            };
            let answer = match asked {
                Ok(answer) if answer.status().as_u16() < 400 => answer,
                // (No connection at all is no reason to ask for a plain one.)
                Err(e) if only_plain.as_deref().is_some_and(|url| !self.is_there(url)) => {
                    return Err(Error::Network(describe_transport_error(&here, &e)))
                }
                _ if only_plain.is_some() => return Err(ask_first(only_plain.unwrap_or_default())),
                Ok(answer) => answer,
                Err(e) => return Err(Error::Network(describe_transport_error(&here, &e))),
            };
            let code = answer.status().as_u16();
            if code == 404 {
                return Err(Error::NotFound(format!("Nothing was found at {here}")));
            }
            if code >= 400 {
                return Err(Error::Status { code, url: here });
            }
            match header(&answer, "location") {
                Some(next) if answer.status().is_redirection() => {
                    here = address_from(&here, next)
                        .ok_or_else(|| Error::Parse(format!("{here} redirects to something that is not an address")))?;
                    // (not shown)
                    let secure = crate::listen::over_https(&here);
                    only_plain = (!plain && secure != here).then(|| std::mem::replace(&mut here, secure));
                }
                _ => return Ok((answer, here)),
            }
        }
        Err(Error::Network(format!("{url} redirects too many times"))) // (not shown)
    }

    fn leaves_a_third(&self) -> bool {
        self.leaves_a_third.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Where a third is to be left, how much there is has to be known before a request,
    /// not after it: other programs on this device use the same allowance. So it is asked
    /// for whenever a minute has passed. This question itself takes nothing from it
    /// (<https://docs.github.com/en/rest/rate-limit/rate-limit>). Where it goes
    /// unanswered, what is asked next brings the numbers along.
    fn learn_allowance(&self) {
        // (Held while asking: whoever else needs to know waits for this answer.)
        let mut asked = self.allowance_asked.lock().unwrap();
        if asked.is_some_and(|then| then.elapsed() < Duration::from_secs(60)) {
            return;
        }
        *asked = Some(std::time::Instant::now());
        let request = self.request(&format!("{}rate_limit", self.github_api)); // (not shown)
        let answer = request.config().timeout_global(Some(Duration::from_secs(10))).build().call();
        let Some(mut answer) = answer.ok().filter(|answer| answer.status().is_success()) else { return };
        let Ok(said) = read_text(&mut answer) else { return };
        let Ok(said) = serde_json::from_str::<serde_json::Value>(&said) else { return };
        for (name, quota) in [("core", &self.quota), ("search", &self.search_quota)] {
            let number = |field: &str| said["resources"][name][field].as_u64(); // (not shown)
            if let (Some(remaining), Some(limit), Some(resets_at)) =
                (number("remaining"), number("limit"), number("reset"))
            {
                self.take_note(quota, Quota { remaining, limit, resets_at });
            }
        }
    }

    /// What to do about GitHub's allowance being used up.
    fn wait_hint(&self) -> String {
        if self.leaves_a_third() {
            return "What is left of it is kept for the person's own apps. Try again within the hour.".to_string();
        }
        match self.github_token.is_some() {
            true => "Try again in a few minutes.",
            false => "Sign in to GitHub in Settings to raise the limit, or try again later.",
        }
        .to_string()
    }

    /// GitHub said its allowance is spent until a time it gave: until then it is not
    /// asked at all. Every request past that point is refused, and counts against
    /// the next hour's allowance as well. Where a third is to be left, that is where it
    /// ends, and each request is counted as it is sent: a search sends many at once.
    fn github_spent(&self, url: &str) -> bool {
        if !url.starts_with(&self.github_api) {
            return false;
        }
        let leaves_a_third = self.leaves_a_third();
        if leaves_a_third {
            self.learn_allowance();
        }
        let mut quota = self.quota_for(url).lock().unwrap();
        let Some(quota) = quota.as_mut().filter(|quota| quota.resets_at > unix_now()) else { return false };
        if quota.remaining <= if leaves_a_third { quota.limit / 3 } else { 0 } {
            return true;
        }
        if leaves_a_third {
            quota.remaining -= 1;
        }
        false
    }

    /// A request for an answer to read (not a file to download), held to
    /// [`ANSWER_DEADLINE`] in all: a server that trickles keeps a search waiting no
    /// longer than that, however it does it.
    fn ask(&self, url: &str) -> Result<Answer> {
        self.call_within(url, Some(ANSWER_DEADLINE))
    }

    /// A file to keep: no deadline, and as it is on the server. Only a file of plain
    /// text may come packed, which for an app list of many megabytes is worth having.
    fn call(&self, url: &str) -> Result<Answer> {
        let path = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
        let text = [".json", ".xml", ".svg", ".txt", ".csv"].iter().any(|end| path.ends_with(end)); // (not shown)
        self.call_trying(url, None, 0, None, !text, true)
    }

    fn call_within(&self, url: &str, deadline: Option<Duration>) -> Result<Answer> {
        self.call_trying(url, deadline, 0, None, false, true)
    }

    /// The same, asking only for what comes after the first `from` bytes (0: all), and
    /// only if the file is still the one `tag` named (its ETag or date): a server whose
    /// file has changed since then answers with the whole new one.
    fn call_from(&self, url: &str, deadline: Option<Duration>, from: u64, tag: Option<&str>) -> Result<Answer> {
        self.call_trying(url, deadline, from, tag, true, true)
    }

    /// The same, saying whether the file is wanted as it is, not packed for the way, and
    /// whether a request the server hung up on may be asked again.
    fn call_trying(
        &self,
        url: &str,
        deadline: Option<Duration>,
        from: u64,
        tag: Option<&str>,
        as_it_is: bool,
        again: bool,
    ) -> Result<Answer> {
        if self.github_spent(url) {
            return Err(Error::RateLimited { source: "GitHub", hint: self.wait_hint() });
        }
        let ask = || {
            let mut request = self.request(url);
            if as_it_is {
                // Not packed for the way: a server that calls a `.tar.gz` a packed `.tar`
                // would have it unpacked here, which is no longer the file its checksum is
                // of, nor one whose bytes can be counted on from.
                // [A server that packs it all the same is still unpacked: ureq has no way
                // to be told not to.]
                request = request.header("Accept-Encoding", "identity");
            }
            if from > 0 {
                request = request.header("Range", &format!("bytes={from}-"));
                if let Some(tag) = tag {
                    request = request.header("If-Range", tag);
                }
            }
            let request = match deadline {
                Some(deadline) => request.config().timeout_global(Some(deadline)).build(),
                None => request,
            };
            request.call()
        };
        // A connection kept from an earlier request is looked at before it is used
        // again, but the server may close it just after that look (many close one left
        // idle for five seconds): the request goes down it and nothing comes back. It is
        // asked again, once, on a new connection. Not a private request: one of those
        // hands over a code that works a single time, which must not be sent twice.
        let answered = match ask() {
            Err(ureq::Error::Io(lost)) if again && hung_up(&lost) => ask(),
            other => other,
        };
        match answered {
            Ok(resp) if resp.status().as_u16() < 400 => {
                self.note_quota(url, &resp);
                Ok(resp)
            }
            Ok(resp) => {
                let code = resp.status().as_u16();
                self.note_quota(url, &resp);
                let github = url.starts_with(&self.github_api);
                let exhausted =
                    header(&resp, "x-ratelimit-remaining") == Some("0") || header(&resp, "retry-after").is_some();
                if github && (code == 429 || (code == 403 && exhausted)) {
                    // Told to wait without being told until when: a minute, or what
                    // `retry-after` says.
                    let wait = header(&resp, "retry-after").and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(60);
                    let now =
                        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let mut quota = self.quota_for(url).lock().unwrap();
                    let known = quota.as_ref().filter(|q| q.remaining == 0 && q.resets_at > now).is_some();
                    if !known {
                        let limit = quota.as_ref().map_or(60, |q| q.limit);
                        *quota = Some(Quota { remaining: 0, limit, resets_at: now + wait.min(3600) });
                    }
                    drop(quota);
                    Err(Error::RateLimited { source: "GitHub", hint: self.wait_hint() })
                } else if code == 429 {
                    // Another store asking for a rest: kept, so the person can be told
                    // until when (a minute where it does not say).
                    let wait = header(&resp, "retry-after").and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(60);
                    let now =
                        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let source = store_at(url);
                    let mut held = self.held.lock().unwrap();
                    held.retain(|spent| spent.source != source);
                    held.push(Spent { source, until: now + wait.min(3600) });
                    Err(Error::Status { code, url: url.to_string() })
                } else if code == 404 {
                    Err(Error::NotFound(format!("Nothing was found at {url}")))
                } else {
                    Err(Error::Status { code, url: url.to_string() })
                }
            }
            Err(ureq::Error::RequireHttpsOnly(went)) => {
                // Where it was sent: the address asked for, or one it led to.
                Err(Error::PlainHttp { url: url.to_string(), host: host_of(&went) })
            }
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }
}

/// Whether a request failed because the other end had closed the connection.
#[cfg(feature = "net")]
fn hung_up(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    matches!(error.kind(), UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe)
}

/// An answer from a server, whatever its status.
#[cfg(feature = "net")]
type Answer = ureq::http::Response<ureq::Body>;

/// One of an answer's headers, as text.
#[cfg(feature = "net")]
fn header<'a>(answer: &'a Answer, name: &str) -> Option<&'a str> {
    answer.headers().get(name).and_then(|value| value.to_str().ok())
}

/// The text of an answer, or the error its status is: what every request but the
/// main one (`call_within`) makes of what came back.
#[cfg(feature = "net")]
fn text_of(url: &str, sent: std::result::Result<Answer, ureq::Error>) -> Result<String> {
    match sent {
        Ok(mut resp) if resp.status().as_u16() < 400 => read_text(&mut resp),
        Ok(resp) if resp.status().as_u16() == 404 => Err(Error::NotFound(format!("Nothing was found at {url}"))),
        Ok(resp) => Err(Error::Status { code: resp.status().as_u16(), url: url.to_string() }),
        Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
    }
}

/// An answer's body as text (at most 10 MB, as before).
#[cfg(feature = "net")]
fn read_text(answer: &mut Answer) -> Result<String> {
    answer.body_mut().read_to_string().map_err(|e| Error::Network(e.to_string()))
}

/// The host of an address, for saying where something comes from.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest).rsplit('@').next().unwrap_or("").to_string()
}

/// An error of fetching `url`, naming only the place it is at: for an address that opens
/// something to whoever has it, which is not to be shown on a page or kept in a log.
pub fn naming_its_host_only(error: Error, url: &str) -> Error {
    let host = host_of(url);
    let without = |said: String| said.replace(url, &host);
    match error {
        Error::Status { code, url } => Error::Status { code, url: host_of(&url) },
        Error::Network(said) => Error::Network(without(said)),
        Error::NotFound(said) => Error::NotFound(without(said)),
        Error::Parse(said) => Error::Parse(without(said)),
        Error::Unsupported(said) => Error::Unsupported(without(said)),
        other => other,
    }
}

/// [`Http::download_resuming`] from an address that is a key of sorts (see
/// [`naming_its_host_only`]).
pub fn download_signed(
    http: &dyn Http,
    url: &str,
    dest: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<String> {
    http.download_resuming(url, dest, progress).map_err(|e| naming_its_host_only(e, url))
}

/// A sentence a person can act on, instead of the HTTP library's internals.
#[cfg(feature = "net")]
fn describe_transport_error(url: &str, error: &ureq::Error) -> String {
    let host = url.split("://").nth(1).unwrap_or(url).split(['/', '?']).next().unwrap_or(url);
    match error {
        ureq::Error::StatusCode(..) => format!("{host} answered with an error"),
        ureq::Error::RequireHttpsOnly(_) => {
            format!(
                "{host} was asked for over plain http, which Crumpet Market uses only for devices on your own network."
            )
        }
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => {
            format!("No connection to {host}. Check your internet connection.")
        }
        ureq::Error::Timeout(_) => format!("{host} took too long to answer. Try again."),
        ureq::Error::Io(e)
            if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock =>
        {
            format!("{host} took too long to answer. Try again.")
        }
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            format!("No connection to {host}. Check your internet connection.")
        }
        ureq::Error::Io(_) => format!("{host}: the connection was interrupted. Try again."),
        ureq::Error::ConnectProxyFailed(_) | ureq::Error::InvalidProxyUrl => {
            format!("{host}: the proxy refused the connection. Check your proxy settings.")
        }
        other => format!("couldn't reach {host} ({other})."),
    }
}

#[cfg(feature = "net")]
impl Http for NetHttp {
    fn quota(&self) -> Option<Quota> {
        *self.quota.lock().unwrap()
    }

    fn leave_a_third(&self) {
        self.leaves_a_third.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn get_if_changed(
        &self,
        url: &str,
        etag: Option<&str>,
        modified: Option<&str>,
        max: u64,
    ) -> Result<Option<Changed>> {
        if self.github_spent(url) {
            return Err(Error::RateLimited { source: "GitHub", hint: String::new() });
        }
        let mut request = self.request(url);
        if let Some(etag) = etag {
            request = request.header("If-None-Match", etag);
        }
        if let Some(modified) = modified {
            request = request.header("If-Modified-Since", modified);
        }
        let deadline = if max > LARGE { LARGE_DEADLINE } else { ANSWER_DEADLINE };
        let request = request.config().timeout_global(Some(deadline)).build();
        let mut answer = request.call().map_err(|e| Error::Network(describe_transport_error(url, &e)))?;
        self.note_quota(url, &answer);
        let code = answer.status().as_u16();
        if code == 304 {
            return Ok(None);
        }
        if code >= 400 {
            return Err(Error::Status { code, url: url.to_string() });
        }
        let said = |name: &str| header(&answer, name).map(str::to_string);
        let (etag, modified) = (said("etag"), said("last-modified"));
        let bytes =
            answer.body_mut().with_config().limit(max).read_to_vec().map_err(|e| Error::Network(e.to_string()))?;
        Ok(Some(Changed { bytes, etag, modified }))
    }

    fn listen(
        &self,
        url: &str,
        fits: &dyn Fn(&str) -> bool,
        from: u64,
        plain: bool,
    ) -> Result<crate::listen::stream::Heard> {
        let (answer, landed) = self.reach(url, fits, from, plain)?;
        let number = |name: &str| header(&answer, name).and_then(|said| said.trim().parse::<u64>().ok());
        // (Asked for a part, some servers send the whole.)
        let begins = format!("bytes {from}-"); // (not shown)
        let in_parts = answer.status().as_u16() == 206
            && header(&answer, "content-range").is_some_and(|said| said.starts_with(&begins));
        let kind = header(&answer, "content-type").unwrap_or_default().split(';').next().unwrap_or_default();
        Ok(crate::listen::stream::Heard {
            landed,
            content_type: kind.trim().to_ascii_lowercase(),
            // (Some stations give a length of nought, or of a day.)
            length: number("content-length").filter(|length| *length > 0 && header(&answer, "icy-metaint").is_none()),
            from: if in_parts { from } else { 0 },
            names_every: number("icy-metaint").and_then(|every| usize::try_from(every).ok()).filter(|every| *every > 0),
            body: Box::new(answer.into_body().into_reader()),
        })
    }

    fn is_there(&self, url: &str) -> bool {
        if self.has_proxy && !bypasses_proxy(&self.no_proxy, url) {
            return true;
        }
        let Ok(url) = url.parse::<ureq::http::Uri>() else { return false };
        let port = url.port_u16().unwrap_or(if url.scheme_str() == Some("https") { 443 } else { 80 });
        let Some(host) = url.host().map(|host| host.trim_matches(['[', ']'])) else { return false };
        let Ok(found) = std::net::ToSocketAddrs::to_socket_addrs(&(host, port)) else { return false };
        let as_written = host.parse::<std::net::IpAddr>().is_ok();
        let mut found = found.filter(|at| as_written || !is_at_home(at.ip())).take(3);
        found.any(|at| std::net::TcpStream::connect_timeout(&at, Duration::from_secs(5)).is_ok())
    }

    fn get_range(&self, url: &str, from: u64, length: u64) -> Result<Vec<u8>> {
        let last = from + length.max(1) - 1;
        let begins = format!("bytes {from}-"); // (not shown)
        let request = self
            .request(url)
            .header("Range", &format!("bytes={from}-{last}"))
            // As it is, not packed: the bytes asked for are counted as the file's own.
            .header("Accept-Encoding", "identity")
            // Small parts, of use only while a page is being put together: a server that
            // trickles them does not keep it waiting.
            .config()
            .timeout_global(Some(RANGE_DEADLINE))
            .build();
        let mut answer = request.call().map_err(|e| Error::Network(describe_transport_error(url, &e)))?;
        match answer.status().as_u16() {
            206 if header(&answer, "content-range").is_some_and(|said| said.starts_with(&begins)) => {}
            code if code >= 400 => return Err(Error::Status { code, url: url.to_string() }),
            _ => return Err(Error::Unsupported(format!("{url} is only given whole"))), // (not shown)
        }
        answer.body_mut().with_config().limit(length + 1).read_to_vec().map_err(|e| Error::Network(e.to_string()))
    }

    fn spent(&self) -> Vec<Spent> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let github = self
            .quota
            .lock()
            .unwrap()
            .filter(|quota| quota.remaining == 0 && quota.resets_at > now)
            .map(|quota| Spent { source: "GitHub".to_string(), until: quota.resets_at }); // (not shown)
        let mut held = self.held.lock().unwrap();
        held.retain(|spent| spent.until > now);
        github.into_iter().chain(held.iter().cloned()).collect()
    }

    fn get(&self, url: &str) -> Result<String> {
        read_text(&mut self.ask(url)?)
    }

    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        use ureq::ResponseExt;
        let mut answer = self.ask(url)?;
        let landed = answer.get_uri().to_string();
        Ok((read_text(&mut answer)?, landed))
    }

    fn lands_at(&self, url: &str) -> Result<String> {
        // The answer is dropped unread: only where it was matters.
        Ok(self.follow(url, &|_| true, ANSWER_DEADLINE)?.1)
    }

    fn get_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<(String, String)> {
        let (mut answer, landed) = self.follow(url, fits, ANSWER_DEADLINE)?;
        Ok((read_text(&mut answer)?, landed))
    }

    fn lands_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<String> {
        Ok(self.follow(url, fits, ANSWER_DEADLINE)?.1)
    }

    fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, max: u64) -> Result<Vec<u8>> {
        let within = if max > LARGE { LARGE_DEADLINE } else { ANSWER_DEADLINE };
        let (mut answer, _) = self.follow(url, fits, within)?;
        answer.body_mut().with_config().limit(max).read_to_vec().map_err(|e| Error::Network(e.to_string()))
    }

    fn post_json(&self, url: &str, body: &str) -> Result<String> {
        let mut request = self.agent_for(url).post(url).header("Content-Type", "application/json");
        // GitHub's GraphQL interface, which answers only with a sign-in. (As in
        // `request`: the token goes to the API host and nowhere else.)
        if let Some(token) = self.github_token.as_ref().filter(|_| url.starts_with(&self.github_api)) {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        text_of(url, request.send(body))
    }

    fn github_signed_in(&self) -> bool {
        self.github_token.is_some()
    }

    fn get_private(&self, url: &str) -> Result<String> {
        read_text(&mut self.call_trying(url, Some(ANSWER_DEADLINE), 0, None, false, false)?)
    }

    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        let request =
            self.agent_for(url).get(url).header("Authorization", authorization).header("Accept", "application/json");
        let request = request.config().timeout_global(Some(LARGE_DEADLINE)).build();
        text_of(url, request.call()).map_err(|e| match e {
            // As before: a missing thing is a status like any other here.
            Error::NotFound(_) => Error::Status { code: 404, url: url.to_string() },
            other => other,
        })
    }

    fn signed_leads_to(&self, url: &str, authorization: &str) -> Result<String> {
        let request = self.stopping_for(url).get(url).header("Authorization", authorization);
        let answer = match request.config().timeout_global(Some(ANSWER_DEADLINE)).build().call() {
            Ok(answer) if answer.status().as_u16() < 400 => answer,
            Ok(answer) => return Err(Error::Status { code: answer.status().as_u16(), url: url.to_string() }),
            Err(e) => return Err(Error::Network(describe_transport_error(url, &e))),
        };
        header(&answer, "location")
            .filter(|_| answer.status().is_redirection())
            .and_then(|next| address_from(url, next))
            .ok_or_else(|| Error::Parse(format!("{url} leads nowhere"))) // (not shown)
    }

    fn get_signed_bytes(
        &self,
        url: &str,
        authorization: &str,
        wanted: &[&str],
        most: u64,
    ) -> Result<crate::http::Fetched> {
        let sent = self.agent_for(url).get(url).header("Authorization", authorization).call();
        match sent {
            Ok(mut resp) if resp.status().as_u16() < 400 => {
                let headers = wanted
                    .iter()
                    .filter_map(|name| header(&resp, name).map(|value| (name.to_string(), value.to_string())))
                    .collect();
                // Unpacked by the library where it came packed (gzip), as it does.
                let bytes = resp
                    .body_mut()
                    .with_config()
                    .limit(most)
                    .read_to_vec()
                    .map_err(|e| Error::Network(e.to_string()))?;
                Ok((bytes, headers))
            }
            Ok(resp) => Err(Error::Status { code: resp.status().as_u16(), url: url.to_string() }),
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }

    fn put_signed(&self, url: &str, authorization: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<()> {
        let mut request = self.agent_for(url).put(url).header("Authorization", authorization);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        match request.send(body) {
            Ok(resp) if resp.status().as_u16() < 400 => Ok(()),
            Ok(resp) => Err(Error::Status { code: resp.status().as_u16(), url: url.to_string() }),
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }

    fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
        let request = self
            .agent_for(url)
            .post(url)
            .header("Authorization", authorization)
            // GitHub's own kind of answer from GitHub; plain JSON from anyone else.
            .header(
                "Accept",
                if host_of(url) == "api.github.com" { "application/vnd.github+json" } else { "application/json" },
            )
            .header("Content-Type", "application/json");
        text_of(url, request.send(body)).map_err(|e| match e {
            Error::NotFound(_) => Error::Status { code: 404, url: url.to_string() },
            other => other,
        })
    }

    fn submit_json(&self, url: &str, body: &str) -> Result<String> {
        match self.agent_for(url).post(url).header("Content-Type", "application/json").send(body) {
            Ok(mut resp) if resp.status().as_u16() < 400 => read_text(&mut resp),
            // A refusal comes with its reason, which is what the person needs to see.
            Ok(mut resp) => match read_text(&mut resp) {
                Ok(text) if text.trim_start().starts_with('{') => Ok(text),
                _ => Err(Error::Status { code: resp.status().as_u16(), url: url.to_string() }),
            },
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }

    fn post_form(&self, url: &str, body: &str) -> Result<String> {
        let request = self
            .agent_for(url)
            .post(url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json");
        text_of(url, request.send(body)).map_err(|e| match e {
            Error::NotFound(_) => Error::Status { code: 404, url: url.to_string() },
            other => other,
        })
    }

    fn ask_form(&self, url: &str, body: &str) -> Result<String> {
        let request = self
            .agent_for(url)
            .post(url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .config()
            .timeout_global(Some(ANSWER_DEADLINE))
            .build();
        match request.send(body) {
            Ok(mut resp) if (400..500).contains(&resp.status().as_u16()) => {
                let code = resp.status().as_u16();
                let said = read_text(&mut resp).ok().filter(|text| text.trim_start().starts_with('{'));
                said.ok_or_else(|| Error::Status { code, url: url.to_string() })
            }
            sent => text_of(url, sent),
        }
    }

    fn speak(&self, url: &str, tell: Option<&str>) -> Result<(u16, String)> {
        // (What is told may be a password.)
        if !is_local(url) {
            return Err(Error::Unsupported(format!("{url} is not on your own network.")));
            // (not shown)
        }
        let sent = match tell {
            Some(tell) => self.agent_for(url).post(url).header("Content-Type", "application/json").send(tell),
            None => self.agent_for(url).get(url).call(),
        };
        match sent {
            Ok(mut resp) => Ok((resp.status().as_u16(), read_text(&mut resp)?)),
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }

    fn talk(&self, url: &str, form: &str, cookie: &str) -> Result<(String, Option<String>)> {
        let mut request = self.agent_for(url).post(url).header("Content-Type", "application/x-www-form-urlencoded");
        // Such programs check where a request says it comes from: from themselves.
        if let Some(origin) = url.find("/api/").map(|at| &url[..at]) {
            request = request.header("Referer", origin).header("Origin", origin);
        }
        if !cookie.is_empty() {
            request = request.header("Cookie", cookie);
        }
        match request.send(form) {
            Ok(mut resp) if resp.status().as_u16() < 400 => {
                // "NAME=value; HttpOnly; path=/": the first part is the cookie.
                let handed =
                    header(&resp, "set-cookie").and_then(|all| all.split(';').next()).map(|c| c.trim().to_string());
                let text = read_text(&mut resp)?;
                Ok((text, handed.filter(|c| c.contains('='))))
            }
            Ok(resp) => Err(Error::Status { code: resp.status().as_u16(), url: url.to_string() }),
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }

    fn download_resuming(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        // One program at a time: the part has the same name for all of them, and two
        // writing into it would leave a file that is neither's.
        let turn = resume_tag(dest);
        if let Some(folder) = turn.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let Some(_turn) = crate::turn::Turn::now(&turn) else {
            return Err(Error::Unsupported(ALREADY_COMING.to_string()));
        };
        let fetched = self.fetch_resuming(url, dest, progress);
        // (Removed while it is still this one's: nobody else has begun meanwhile.)
        let _ = std::fs::remove_file(crate::turn::lock_of(&turn));
        fetched
    }

    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.download_to(url, dest, progress, true)
    }

    fn download_for_cache(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.download_to(url, dest, progress, false)
    }
}

#[cfg(feature = "net")]
impl NetHttp {
    /// Fetch a file whole; `lasting`: and see it onto the disk before it is used.
    fn download_to(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
        lasting: bool,
    ) -> Result<String> {
        let resp = self.call(url)?;
        let total = header(&resp, "content-length").and_then(|v| v.parse::<u64>().ok());
        if total.is_some_and(|total| total > MOST_DOWNLOADED) {
            return Err(Error::Unsupported(format!("{url} is larger than Crumpet Market downloads by itself.")));
        }
        let mut reader = resp.into_body().into_reader();
        // Write next to the destination and rename, so a cancelled download never
        // leaves something that looks complete. Named for this download alone:
        // `x.tar.gz` and `x.tar.xz` at once must not write into one file.
        let partial = part_beside(dest);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        use std::io::{Read, Write};
        let mut file = std::fs::File::create(&partial)?;
        let unfinished = Unfinished(Some(partial.clone()));
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            let n = match reader.read(&mut buf) {
                Ok(n) => n,
                // Gone quiet for half a minute, or cut off: what was written is no use.
                Err(_) => {
                    return Err(Error::Network(format!("The download from {} stopped. Try again.", host_of(url))))
                }
            };
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            done += n as u64;
            // A server that says nothing of the size, or says too little, is held
            // to the same most.
            if done > MOST_DOWNLOADED {
                return Err(Error::Unsupported(format!("{url} is larger than Crumpet Market downloads by itself.")));
            }
            if !progress(done, total) {
                return Err(Error::Cancelled);
            }
        }
        file.flush()?;
        if lasting {
            let _ = file.sync_all();
        }
        drop(file);
        std::fs::rename(&partial, dest)?;
        unfinished.done();
        if lasting {
            crate::library::on_disk(dest);
        }
        Ok(hex(&hasher.finalize()))
    }
}

/// Another Crumpet app, or the command line, is fetching the very same file just now.
pub const ALREADY_COMING: &str = "Another Crumpet app is already downloading this. Wait until it has finished.";

/// Whether some program is fetching to `dest` just now (see `Http::download_resuming`).
pub fn being_fetched(dest: &Path) -> bool {
    let tag = resume_tag(dest);
    crate::turn::lock_of(&tag).exists() && crate::turn::Turn::now(&tag).is_none()
}

/// The address `next`, given by a redirect from `here`, stands for: a whole one, or one
/// written relative to `here`. `None` where it is no address of a page or file.
pub(crate) fn address_from(here: &str, next: &str) -> Option<String> {
    let next = next.trim();
    let whole = |scheme: &str| next.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme));
    if whole("https://") || whole("http://") {
        return Some(next.to_string());
    }
    if let Some(rest) = next.strip_prefix("//") {
        return Some(format!("https://{rest}"));
    }
    // Any other kind of link ("mailto:", "itms-apps:").
    if next.is_empty() || next.split(['/', '?', '#']).next().is_some_and(|first| first.contains(':')) {
        return None;
    }
    let here = here.split('#').next().unwrap_or(here);
    let bare = here.split('?').next().unwrap_or(here);
    let origin = bare.find("://").map_or(0, |at| at + 3);
    let path = bare[origin..].find('/').map_or(bare.len(), |at| origin + at);
    let (site, path) = bare.split_at(path);
    match next.chars().next()? {
        '#' => return Some(here.to_string()),
        '?' => return Some(format!("{site}{}{next}", if path.is_empty() { "/" } else { path })),
        '/' => return Some(format!("{site}{next}")),
        _ => {}
    }
    let (steps, rest) = next.split_at(next.find(['?', '#']).unwrap_or(next.len()));
    let mut folders: Vec<&str> = path.split('/').skip(1).collect();
    folders.pop();
    for step in steps.split('/') {
        match step {
            "." => {}
            ".." => drop(folders.pop()),
            step => folders.push(step),
        }
    }
    if steps.ends_with("..") || steps.ends_with("/.") || steps == "." {
        folders.push("");
    }
    Some(format!("{site}/{}{rest}", folders.join("/")))
}

/// An unfinished file that goes when this does, unless it was [`Unfinished::done`]:
/// however a download ends, a full disk included, it leaves nothing nobody will use.
#[cfg(feature = "net")]
struct Unfinished(Option<PathBuf>);

#[cfg(feature = "net")]
impl Unfinished {
    fn done(mut self) {
        self.0 = None;
    }
}

#[cfg(feature = "net")]
impl Drop for Unfinished {
    fn drop(&mut self) {
        if let Some(file) = self.0.take() {
            let _ = std::fs::remove_file(file);
        }
    }
}

#[cfg(feature = "net")]
impl NetHttp {
    /// The work of [`Http::download_resuming`], for the one program whose turn it is.
    fn fetch_resuming(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        use std::io::{Read, Write};
        let partial = resume_file(dest);
        let note_file = resume_tag(dest);
        // Carried on only from a part Crumpet Market itself left, of a file the server named (an
        // ETag, or its date), and only if the server still has that file. The note says
        // how long the part was and its checksum: a part that is not that (planted
        // beside it, or changed since) is not built on, nor is one of a file replaced
        // at the same address. Otherwise the download starts again.
        let mut hasher = Sha256::new();
        let note = Note::read(&note_file);
        let mut had = 0;
        if let Some(note) = &note {
            if let Ok(mut before) = std::fs::File::open(&partial) {
                let mut buf = vec![0u8; 64 * 1024];
                let mut length = 0u64;
                loop {
                    let n = before.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buf[..n]);
                    length += n as u64;
                }
                if length == note.length && length > 0 && hex(&hasher.clone().finalize()) == note.sha256 {
                    had = length;
                }
            }
        }
        if had == 0 {
            hasher = Sha256::new();
        }
        let tag = note.as_ref().map(|note| note.tag.as_str()).filter(|_| had > 0);
        let resp = match self.call_from(url, None, had, tag) {
            Ok(resp) => resp,
            // The server will not give the rest (the part is already the whole file, or
            // the file there is now shorter): from the start, once.
            // (Only that: a server in passing trouble does not cost the part.)
            Err(Error::Status { code: 416, .. }) if had > 0 => {
                forget_resume(dest);
                return self.fetch_resuming(url, dest, progress);
            }
            Err(e) => return Err(e),
        };
        // ("206", from where it stopped; anything else is the whole file again.)
        let carried_on = had > 0
            && resp.status().as_u16() == 206
            && header(&resp, "content-range").is_some_and(|range| range.starts_with(&format!("bytes {had}-"))); // (not shown)
        let rest = header(&resp, "content-length").and_then(|v| v.parse::<u64>().ok());
        let mut done = if carried_on { had } else { 0 };
        let total = rest.map(|rest| rest + done);
        if total.is_some_and(|total| total > MOST_DOWNLOADED) {
            return Err(Error::Unsupported(format!("{url} is larger than Crumpet Market downloads by itself.")));
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // What the server calls this file, for the next try. A weak ETag ("W/…") does
        // not promise the same bytes, so the date is used; with neither, nothing is
        // kept to carry on from.
        let named = match (carried_on, &note) {
            (true, Some(note)) => Some(note.tag.clone()),
            _ => header(&resp, "etag")
                .filter(|tag| !tag.starts_with("W/")) // (not shown)
                .or_else(|| header(&resp, "last-modified"))
                .map(str::to_string),
        };
        let mut file = if carried_on {
            std::fs::OpenOptions::new().append(true).open(&partial)?
        } else {
            hasher = Sha256::new();
            let _ = std::fs::remove_file(&note_file);
            std::fs::File::create(&partial)?
        };
        // Stopped part way (paused, cancelled, cut off): what came is kept with its note.
        let keep = |file: std::fs::File, hasher: &Sha256, done: u64| {
            drop(file);
            match &named {
                Some(tag) if done > 0 => {
                    Note { tag: tag.clone(), length: done, sha256: hex(&hasher.clone().finalize()) }.write(&note_file)
                }
                _ => forget_resume(dest),
            }
        };
        let mut reader = resp.into_body().into_reader();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(n) => n,
                Err(_) => {
                    keep(file, &hasher, done);
                    return Err(Error::Network(format!("The download from {} stopped. Try again.", host_of(url))));
                }
            };
            if n == 0 {
                break;
            }
            if let Err(e) = file.write_all(&buf[..n]) {
                // (A full disk: nothing half-written is kept to trip over.)
                drop(file);
                forget_resume(dest);
                return Err(e.into());
            }
            hasher.update(&buf[..n]);
            done += n as u64;
            if done > MOST_DOWNLOADED {
                drop(file);
                forget_resume(dest);
                return Err(Error::Unsupported(format!("{url} is larger than Crumpet Market downloads by itself.")));
            }
            if !progress(done, total) {
                keep(file, &hasher, done);
                return Err(Error::Cancelled);
            }
        }
        // Shorter than the server said it would be: cut off, not finished.
        if total.is_some_and(|total| done < total) {
            keep(file, &hasher, done);
            return Err(Error::Network(format!("The download from {} stopped. Try again.", host_of(url))));
        }
        file.flush()?;
        // On the disk before it takes its name (see `library::on_disk`).
        let _ = file.sync_all();
        drop(file);
        std::fs::rename(&partial, dest)?;
        crate::library::on_disk(dest);
        let _ = std::fs::remove_file(&note_file);
        Ok(hex(&hasher.finalize()))
    }
}

/// The most one download may be: far more than any release file, and less than a
/// server sending without end could fill a disk with.
pub const MOST_DOWNLOADED: u64 = 32 << 30;

/// Where an unfinished download to `dest` is kept between tries (see
/// `Http::download_resuming`): beside it, `<name>.part`.
pub fn resume_file(dest: &Path) -> std::path::PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// Where the note about that unfinished file is kept (see `Http::download_resuming`):
/// in the folder given to [`keep_resume_notes_in`], which is Crumpet Market's own and nobody
/// else's to write in, under a name made from where the part is; beside the part
/// (`<name>.part.tag`) only where no such folder was given.
pub fn resume_tag(dest: &Path) -> std::path::PathBuf {
    match RESUME_NOTES.get() {
        Some(folder) => {
            let part = resume_file(dest);
            folder.join(format!("{}.note", &hex(&Sha256::digest(part.to_string_lossy().as_bytes()))[..32]))
        }
        None => {
            let mut name = dest.file_name().unwrap_or_default().to_os_string();
            name.push(".part.tag");
            dest.with_file_name(name)
        }
    }
}

static RESUME_NOTES: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Keep the notes about unfinished downloads in this folder (Crumpet Market's own cache), made
/// if need be. Said once, at the start.
pub fn keep_resume_notes_in(folder: &Path) {
    if std::fs::create_dir_all(folder).is_ok() {
        let _ = RESUME_NOTES.set(folder.to_path_buf());
    }
}

/// What is kept about an unfinished download: what the server called the file, and how
/// long the part was and its checksum when Crumpet Market left it.
struct Note {
    tag: String,
    length: u64,
    sha256: String,
}

impl Note {
    fn read(file: &Path) -> Option<Note> {
        let text = std::fs::read_to_string(file).ok()?;
        let mut lines = text.lines();
        let (sha256, length, tag) = (lines.next()?, lines.next()?.parse().ok()?, lines.next()?);
        (!tag.trim().is_empty()).then(|| Note { tag: tag.trim().to_string(), length, sha256: sha256.to_string() })
    }

    fn write(&self, file: &Path) {
        // (The cache may have been cleared since the start.)
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if std::fs::write(file, format!("{}\n{}\n{}\n", self.sha256, self.length, self.tag)).is_err() {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Throw away an unfinished download to `dest`, and what was kept about it.
pub fn forget_resume(dest: &Path) {
    let _ = std::fs::remove_file(resume_file(dest));
    let _ = std::fs::remove_file(resume_tag(dest));
}

/// A name beside `dest` for the download on its way there, its own among any
/// others going at once: `dest`'s whole name, this process and a count.
pub fn part_beside(dest: &Path) -> std::path::PathBuf {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{n}.part", std::process::id()));
    dest.with_file_name(name)
}

/// Drop the answers in this folder (a [`CachedHttp`]'s) that nobody has asked for again in
/// `most`: each search and page leaves some, and nothing else ever takes them away. (What
/// is asked for again is written anew, so its date is the last time it was wanted.) Only
/// files named as an answer is, whatever else is there. Says how many went.
pub fn forget_older_than(dir: &Path, most: Duration) -> usize {
    let answer = |name: &str| {
        let stem = name.strip_suffix(".json").or_else(|| name.strip_suffix(".part"));
        stem.is_some_and(|stem| stem.len() == 32 && stem.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    let old = |entry: &std::fs::DirEntry| {
        // (Of the entry itself: what a link points at is not looked at, nor removed.)
        let meta = entry.metadata().ok().filter(|meta| meta.is_file());
        let changed = meta.and_then(|meta| meta.modified().ok());
        changed.and_then(|at| at.elapsed().ok()).is_some_and(|age| age > most)
    };
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter(|entry| answer(&entry.file_name().to_string_lossy()) && old(entry))
        .filter(|entry| std::fs::remove_file(entry.path()).is_ok())
        .count()
}

/// Remembers GET responses on disk for `ttl`. With 60 unauthenticated GitHub requests an
/// hour, not asking twice is the difference between a usable store and an error page.
pub struct CachedHttp<H> {
    inner: H,
    dir: PathBuf,
    ttl: Duration,
    /// The addresses being asked just now: a second asking of one waits for the
    /// first's answer and reads it from the cache, not the network. (At start, two
    /// parts of the store asked GitHub for the same releases at once: two of its
    /// sixty requests an hour for one answer.)
    asking: std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<std::sync::Mutex<()>>>>,
}

impl<H: Http> CachedHttp<H> {
    pub fn new(inner: H, dir: PathBuf, ttl: Duration) -> Self {
        CachedHttp { inner, dir, ttl, asking: Default::default() }
    }

    fn path_for(&self, url: &str) -> PathBuf {
        self.dir.join(format!("{}.json", &hex(&Sha256::digest(url.as_bytes()))[..32]))
    }
}

impl<H: Http> CachedHttp<H> {
    /// Answer from the cache while it is fresh; otherwise ask, remember, and fall back
    /// to a stale answer when the network or the allowance fails.
    fn cached(&self, key: &str, ask: impl FnOnce() -> Result<String>) -> Result<String> {
        let turn = self.asking.lock().unwrap().entry(key.to_string()).or_default().clone();
        let answer = {
            let _mine = turn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            self.cached_now(key, ask)
        };
        let mut asking = self.asking.lock().unwrap();
        // The last one out takes the address off the list.
        if std::sync::Arc::strong_count(&turn) == 2 {
            asking.remove(key);
        }
        answer
    }

    fn cached_now(&self, key: &str, ask: impl FnOnce() -> Result<String>) -> Result<String> {
        let path = self.path_for(key);
        // An empty file is not an answer: it is what a device that lost power in the
        // middle of writing one leaves behind.
        let cached = || std::fs::read_to_string(&path).ok().filter(|body| !body.is_empty());
        let fresh = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age < self.ttl);
        if fresh {
            if let Some(body) = cached() {
                return Ok(body);
            }
        }
        match ask() {
            Ok(body) => {
                // Written beside it and moved into place, so that what is there is
                // always a whole answer or the one before it.
                if !body.is_empty() && std::fs::create_dir_all(&self.dir).is_ok() {
                    let partial = path.with_extension("part");
                    if std::fs::write(&partial, &body).is_ok() && std::fs::rename(&partial, &path).is_err() {
                        let _ = std::fs::remove_file(&partial);
                    }
                }
                Ok(body)
            }
            // Offline, rate limited, or the server in trouble of its own: a stale
            // answer beats no answer.
            Err(e @ (Error::Network(_) | Error::RateLimited { .. } | Error::Status { code: 429 | 500..=599, .. })) => {
                cached().ok_or(e)
            }
            Err(e) => Err(e),
        }
    }
}

impl<H: Http> Http for CachedHttp<H> {
    fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, max: u64) -> Result<Vec<u8>> {
        self.inner.get_only_now(url, fits, max)
    }

    fn download_for_cache(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.inner.download_for_cache(url, dest, progress)
    }

    fn get_range(&self, url: &str, from: u64, length: u64) -> Result<Vec<u8>> {
        self.inner.get_range(url, from, length)
    }

    fn listen(
        &self,
        url: &str,
        fits: &dyn Fn(&str) -> bool,
        from: u64,
        plain: bool,
    ) -> Result<crate::listen::stream::Heard> {
        self.inner.listen(url, fits, from, plain)
    }

    fn is_there(&self, url: &str) -> bool {
        self.inner.is_there(url)
    }

    fn get(&self, url: &str) -> Result<String> {
        self.cached(url, || self.inner.get(url))
    }

    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        self.inner.get_landed(url)
    }

    fn lands_at(&self, url: &str) -> Result<String> {
        self.cached(&format!("lands at\n{url}"), || self.inner.lands_at(url))
    }

    fn get_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<(String, String)> {
        fitting(url, fits)?;
        // Kept as one: where it was, and what was there. (An address has no line breaks.)
        let kept = self
            .cached(&only(url), || self.inner.get_only(url, fits).map(|(text, landed)| format!("{landed}\n{text}")))?;
        let (landed, text) = kept.split_once('\n').unwrap_or((url, &kept));
        fitting(landed, fits)?;
        Ok((text.to_string(), landed.to_string()))
    }

    fn lands_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<String> {
        fitting(url, fits)?;
        let landed = self.cached(&only_lands_at(url), || self.inner.lands_only(url, fits))?;
        fitting(&landed, fits)?;
        Ok(landed)
    }

    fn post_json(&self, url: &str, body: &str) -> Result<String> {
        self.cached(&format!("{url}\n{body}"), || self.inner.post_json(url, body))
    }

    fn post_form(&self, url: &str, body: &str) -> Result<String> {
        self.inner.post_form(url, body)
    }

    fn ask_form(&self, url: &str, body: &str) -> Result<String> {
        self.inner.ask_form(url, body)
    }

    fn get_private(&self, url: &str) -> Result<String> {
        self.inner.get_private(url)
    }

    fn talk(&self, url: &str, form: &str, cookie: &str) -> Result<(String, Option<String>)> {
        self.inner.talk(url, form, cookie)
    }

    fn speak(&self, url: &str, tell: Option<&str>) -> Result<(u16, String)> {
        self.inner.speak(url, tell)
    }

    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.inner.get_signed(url, authorization)
    }

    fn signed_leads_to(&self, url: &str, authorization: &str) -> Result<String> {
        self.inner.signed_leads_to(url, authorization)
    }

    fn get_signed_bytes(
        &self,
        url: &str,
        authorization: &str,
        wanted: &[&str],
        most: u64,
    ) -> Result<crate::http::Fetched> {
        self.inner.get_signed_bytes(url, authorization, wanted, most)
    }

    fn put_signed(&self, url: &str, authorization: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<()> {
        self.inner.put_signed(url, authorization, headers, body)
    }

    fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
        self.inner.post_signed(url, authorization, body)
    }

    fn submit_json(&self, url: &str, body: &str) -> Result<String> {
        self.inner.submit_json(url, body)
    }

    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.inner.download(url, dest, progress)
    }

    fn download_resuming(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.inner.download_resuming(url, dest, progress)
    }

    fn quota(&self) -> Option<Quota> {
        self.inner.quota()
    }

    fn leave_a_third(&self) {
        self.inner.leave_a_third()
    }

    fn spent(&self) -> Vec<Spent> {
        self.inner.spent()
    }

    fn github_signed_in(&self) -> bool {
        self.inner.github_signed_in()
    }

    fn get_if_changed(
        &self,
        url: &str,
        etag: Option<&str>,
        modified: Option<&str>,
        max: u64,
    ) -> Result<Option<Changed>> {
        self.inner.get_if_changed(url, etag, modified, max)
    }

    fn kept(&self, url: &str) -> Option<String> {
        std::fs::read_to_string(self.path_for(url)).ok().filter(|text| !text.is_empty())
    }

    fn stale(&self, url: &str) -> bool {
        // (By a minute at least: one that has just come is new, however short answers are
        // kept. The disk's clock and this one's can be a little apart.)
        let minute = Duration::from_secs(60);
        let kept = std::fs::metadata(self.path_for(url)).ok().filter(|m| m.len() > 0).and_then(|m| m.modified().ok());
        kept.is_some_and(|at| match SystemTime::now().duration_since(at) {
            Ok(age) => age >= self.ttl.max(minute),
            Err(ahead) => ahead.duration() > minute,
        })
    }

    fn fresh(&self, url: &str) -> bool {
        let path = self.path_for(url);
        let young = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age < self.ttl);
        young && std::fs::metadata(&path).is_ok_and(|m| m.len() > 0)
    }
}

impl<H: Http + ?Sized> Http for std::sync::Arc<H> {
    fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, max: u64) -> Result<Vec<u8>> {
        (**self).get_only_now(url, fits, max)
    }

    fn download_for_cache(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        (**self).download_for_cache(url, dest, progress)
    }
    fn listen(
        &self,
        url: &str,
        fits: &dyn Fn(&str) -> bool,
        from: u64,
        plain: bool,
    ) -> Result<crate::listen::stream::Heard> {
        (**self).listen(url, fits, from, plain)
    }

    fn is_there(&self, url: &str) -> bool {
        (**self).is_there(url)
    }

    fn get_range(&self, url: &str, from: u64, length: u64) -> Result<Vec<u8>> {
        (**self).get_range(url, from, length)
    }

    fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
        (**self).post_signed(url, authorization, body)
    }

    fn quota(&self) -> Option<Quota> {
        (**self).quota()
    }

    fn stale(&self, url: &str) -> bool {
        (**self).stale(url)
    }

    fn kept(&self, url: &str) -> Option<String> {
        (**self).kept(url)
    }

    fn fresh(&self, url: &str) -> bool {
        (**self).fresh(url)
    }

    fn leave_a_third(&self) {
        (**self).leave_a_third()
    }

    fn spent(&self) -> Vec<Spent> {
        (**self).spent()
    }

    fn github_signed_in(&self) -> bool {
        (**self).github_signed_in()
    }

    fn get_if_changed(
        &self,
        url: &str,
        etag: Option<&str>,
        modified: Option<&str>,
        max: u64,
    ) -> Result<Option<Changed>> {
        (**self).get_if_changed(url, etag, modified, max)
    }

    fn post_json(&self, url: &str, body: &str) -> Result<String> {
        (**self).post_json(url, body)
    }

    fn talk(&self, url: &str, form: &str, cookie: &str) -> Result<(String, Option<String>)> {
        (**self).talk(url, form, cookie)
    }

    fn speak(&self, url: &str, tell: Option<&str>) -> Result<(u16, String)> {
        (**self).speak(url, tell)
    }

    fn post_form(&self, url: &str, body: &str) -> Result<String> {
        (**self).post_form(url, body)
    }

    fn ask_form(&self, url: &str, body: &str) -> Result<String> {
        (**self).ask_form(url, body)
    }

    fn get_private(&self, url: &str) -> Result<String> {
        (**self).get_private(url)
    }

    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        (**self).get_signed(url, authorization)
    }

    fn signed_leads_to(&self, url: &str, authorization: &str) -> Result<String> {
        (**self).signed_leads_to(url, authorization)
    }

    fn get_signed_bytes(
        &self,
        url: &str,
        authorization: &str,
        wanted: &[&str],
        most: u64,
    ) -> Result<crate::http::Fetched> {
        (**self).get_signed_bytes(url, authorization, wanted, most)
    }

    fn put_signed(&self, url: &str, authorization: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<()> {
        (**self).put_signed(url, authorization, headers, body)
    }

    fn submit_json(&self, url: &str, body: &str) -> Result<String> {
        (**self).submit_json(url, body)
    }

    fn get(&self, url: &str) -> Result<String> {
        (**self).get(url)
    }
    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        (**self).get_landed(url)
    }
    fn lands_at(&self, url: &str) -> Result<String> {
        (**self).lands_at(url)
    }
    fn get_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<(String, String)> {
        (**self).get_only(url, fits)
    }
    fn lands_only(&self, url: &str, fits: &dyn Fn(&str) -> bool) -> Result<String> {
        (**self).lands_only(url, fits)
    }
    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        (**self).download(url, dest, progress)
    }
    fn download_resuming(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        (**self).download_resuming(url, dest, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "net")]
    /// Whichever way an address at home is written.
    #[cfg(feature = "net")]
    #[test]
    fn an_address_at_home_is_known_for_one() {
        for home in [
            "192.168.1.1",
            "100.64.0.9",
            "0.0.0.0",
            "::ffff:10.0.0.1",
            "::192.168.1.1",
            "64:ff9b::c0a8:101",
            "2002:c0a8:101::1",
            "fec0::1",
            "fd00::1",
            "::1",
        ] {
            assert!(super::is_at_home(home.parse().unwrap()), "{home}");
        }
        for out in ["8.8.8.8", "64:ff9b::808:808", "2002:808:808::1", "2606:4700::1111"] {
            assert!(!super::is_at_home(out.parse().unwrap()), "{out}");
        }
    }

    #[test]
    fn a_redirect_is_followed_however_it_is_written() {
        let here = "https://site.example/dl/latest?os=linux#top";
        for (next, there) in [
            ("https://cdn.example/x", "https://cdn.example/x"),
            ("//cdn.example/x", "https://cdn.example/x"),
            ("/x.deb", "https://site.example/x.deb"),
            ("tool-2.1.exe", "https://site.example/dl/tool-2.1.exe"),
            ("../b/./tool.exe?v=1/2", "https://site.example/b/tool.exe?v=1/2"),
            ("?file=x", "https://site.example/dl/latest?file=x"),
            // An address inside the query is only a word in it.
            ("/get?from=https://cdn.example/x", "https://site.example/get?from=https://cdn.example/x"),
            ("get?from=https://cdn.example/x", "https://site.example/dl/get?from=https://cdn.example/x"),
        ] {
            assert_eq!(address_from(here, next).as_deref(), Some(there), "{next}");
        }
        assert_eq!(address_from("https://site.example", "x").as_deref(), Some("https://site.example/x"));
        assert_eq!(address_from(here, "itms-apps://apps.apple.com/x"), None);
        assert_eq!(address_from(here, ""), None);
    }

    #[test]
    fn no_proxy_is_read_as_curl_and_wget_read_it() {
        let listed = no_proxy_list("example.com, .corp.example,*.lan.test, 10.1.2.3:8080,[::1]:80, ");
        assert_eq!(listed, ["example.com", "corp.example", "lan.test", "10.1.2.3", "::1"]);
        for bypassed in
            ["https://example.com/x", "https://dl.example.com/x", "https://a.corp.example/", "http://10.1.2.3:9/"]
        {
            assert!(bypasses_proxy(&listed, bypassed), "{bypassed}");
        }
        for proxied in ["https://notexample.com/x", "https://example.org/", "https://corp.example.net/"] {
            assert!(!bypasses_proxy(&listed, proxied), "{proxied}");
        }
        assert!(bypasses_proxy(&no_proxy_list("*"), "https://anything.example/"));
    }

    /// The same address asked twice at once is asked of the network once.
    #[test]
    fn one_address_asked_twice_at_once_is_one_request() {
        struct Slow(std::sync::atomic::AtomicUsize);
        impl Http for Slow {
            fn get(&self, _: &str) -> Result<String> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(150));
                Ok("[]".to_string())
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let dir = std::env::temp_dir().join(format!("crumpet-cache-once-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let http = CachedHttp::new(Slow(Default::default()), dir.clone(), Duration::from_secs(60));
        std::thread::scope(|scope| {
            let asked: Vec<_> =
                (0..3).map(|_| scope.spawn(|| http.get("https://api.github.com/repos/a/b/releases"))).collect();
            for answer in asked {
                assert_eq!(answer.join().unwrap().unwrap(), "[]");
            }
        });
        assert_eq!(http.inner.0.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(http.asking.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A stand-in GitHub that says the hour's allowance is used up, and another
    /// store that says "too many requests": each is known to be spent, until when.
    #[test]
    #[cfg(feature = "net")]
    fn a_store_that_says_stop_is_known_spent_until_when() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let reset = now + 600;
        let served = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut talk, _) = listener.accept().unwrap();
                let mut asked = [0u8; 2048];
                let read = talk.read(&mut asked).unwrap();
                let asked = String::from_utf8_lossy(&asked[..read]).to_string();
                let answer = if asked.starts_with("GET /api/") {
                    format!("HTTP/1.1 403 Forbidden\r\nx-ratelimit-limit: 60\r\nx-ratelimit-remaining: 0\r\nx-ratelimit-reset: {reset}\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}")
                } else {
                    "HTTP/1.1 429 Too Many Requests\r\nretry-after: 120\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string()
                };
                talk.write_all(answer.as_bytes()).unwrap();
            }
        });
        let http = NetHttp::with_options(None, &format!("http://127.0.0.1:{port}/api"), false);
        assert!(http.spent().is_empty());
        let said = http.get(&format!("http://127.0.0.1:{port}/api/repos/a/b/releases"));
        assert!(matches!(said, Err(Error::RateLimited { .. })), "{said:?}");
        let other = http.get(&format!("http://127.0.0.1:{port}/other"));
        assert!(matches!(other, Err(Error::Status { code: 429, .. })), "{other:?}");
        served.join().unwrap();
        let spent = http.spent();
        assert_eq!(spent[0], Spent { source: "GitHub".to_string(), until: reset });
        assert_eq!(spent[1].source, "127.0.0.1");
        assert!((now + 119..=now + 125).contains(&spent[1].until), "{spent:?}");
        // Asked again meanwhile, GitHub is not bothered: the answer is known.
        assert!(matches!(http.get(&format!("http://127.0.0.1:{port}/api/x")), Err(Error::RateLimited { .. })));
        assert_eq!(super::store_at("https://dl.flathub.org/x"), "Flathub");
    }

    #[test]
    fn plain_http_is_only_for_the_persons_own_network() {
        for local in [
            "http://localhost:8080/api",
            "http://127.0.0.1:9696",
            "http://192.168.1.20/apps.json",
            "http://10.0.0.5",
            "http://172.20.1.1",
            "http://169.254.3.4",
            "http://[::1]:8080",
            "http://[fd12:3456::1]/x",
            "http://nas:8080/list.json",
            "http://nas.local/x",
            "http://media.lan/x",
            "http://box.home.arpa/x",
            "http://user@nas/x",
        ] {
            assert!(is_local(local), "{local}");
        }
        for public in [
            "http://example.com/x",
            "http://8.8.8.8/x",
            "http://172.32.0.1/x",
            "http://[2001:db8::1]/x",
            "http://nas.example.org/x",
            "http://localhost.example.com/x",
            "http://evil.com@8.8.8.8/x",
            "http:///x",
        ] {
            assert!(!is_local(public), "{public}");
        }
    }

    /// Once GitHub says its allowance is spent until a time, it is not asked again
    /// before then: the answer is "rate limited" at once, with nothing sent.
    #[cfg(feature = "net")]
    #[test]
    fn github_is_not_asked_again_until_its_allowance_comes_back() {
        // Nothing listens there: asking would be a network error, not this.
        let http = NetHttp::with_options(None, "http://127.0.0.1:9", false);
        let later = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 600;
        *http.quota.lock().unwrap() = Some(Quota { remaining: 0, limit: 60, resets_at: later });
        assert!(matches!(http.get("http://127.0.0.1:9/repos/a/b"), Err(Error::RateLimited { .. })));
        // Once the time has passed, it is asked again.
        *http.quota.lock().unwrap() = Some(Quota { remaining: 0, limit: 60, resets_at: 1 });
        assert!(matches!(http.get("http://127.0.0.1:9/repos/a/b"), Err(Error::Network(_))));
    }

    /// A stand-in for GitHub with so much of its sixty left. It counts what it is asked,
    /// the question of how much is left apart.
    #[cfg(feature = "net")]
    fn github_with(left: u64) -> (NetHttp, String, std::sync::Arc<std::sync::atomic::AtomicU64>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (counted, resets_at) = (asked.clone(), unix_now() + 600);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (mut stream, counted) = (stream.unwrap(), counted.clone());
                std::thread::spawn(move || {
                    let mut request = [0; 4096];
                    let length = stream.read(&mut request).unwrap_or(0);
                    let about_itself = request[..length].starts_with(b"GET /rate_limit ");
                    let used = counted.fetch_add(u64::from(!about_itself), std::sync::atomic::Ordering::SeqCst);
                    let left = left.saturating_sub(used + u64::from(!about_itself));
                    let numbers = format!(r#"{{"limit":60,"remaining":{left},"reset":{resets_at}}}"#);
                    let body = format!(r#"{{"resources":{{"core":{numbers}}}}}"#);
                    // Long enough that those asked at once are all on their way.
                    std::thread::sleep(Duration::from_millis(50));
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nX-RateLimit-Limit: 60\r\nX-RateLimit-Remaining: {left}\r\n\
                         X-RateLimit-Reset: {resets_at}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });
        (NetHttp::with_options(None, &address, false), address, asked)
    }

    #[cfg(feature = "net")]
    #[test]
    fn the_last_third_of_githubs_allowance_is_left_alone() {
        use std::sync::atomic::Ordering::SeqCst;
        // Nothing was asked yet, and others on this device have used up two thirds.
        let (http, address, asked) = github_with(20);
        http.leave_a_third();
        let refused = http.get(&format!("{address}repos/a/b")).unwrap_err();
        assert!(refused.to_string().contains("kept for the person's own apps"), "{refused}");
        assert_eq!(asked.load(SeqCst), 0);

        // Many asked at the same moment stop at the same place.
        let (http, address, asked) = github_with(25);
        http.leave_a_third();
        let answered = std::thread::scope(|scope| {
            let all: Vec<_> = (0..12)
                .map(|n| (n, &http, &address))
                .map(|(n, http, address)| scope.spawn(move || http.get(&format!("{address}repos/a/{n}")).is_ok()))
                .collect();
            all.into_iter().filter_map(|one| one.join().ok()).filter(|answered| *answered).count()
        });
        assert_eq!((answered, asked.load(SeqCst)), (5, 5));

        // Whoever is not told to leave any goes on.
        let (http, address, _) = github_with(20);
        assert!((0..3).all(|_| http.get(&format!("{address}repos/a/b")).is_ok()));
    }

    #[cfg(feature = "net")]
    #[test]
    fn what_github_has_left_is_the_least_it_said_within_the_hour() {
        let http = NetHttp::with_options(None, "http://127.0.0.1:9", false);
        let said = |remaining, resets_at| Quota { remaining, limit: 60, resets_at };
        let left = || http.quota().unwrap().remaining;
        http.take_note(&http.quota, said(30, 9_000));
        http.take_note(&http.quota, said(33, 9_000));
        assert_eq!(left(), 33, "as GitHub said it last, for whoever leaves nothing");
        http.leave_a_third();
        http.take_note(&http.quota, said(30, 9_000));
        http.take_note(&http.quota, said(33, 9_001));
        assert_eq!(left(), 30);
        http.take_note(&http.quota, said(60, 12_600));
        assert_eq!(left(), 60, "a new hour");

        // Its searches are counted apart, and kept back the same way.
        let quota = Quota { remaining: 3, limit: 10, resets_at: unix_now() + 60 };
        http.take_note(&http.search_quota, quota);
        *http.allowance_asked.lock().unwrap() = Some(std::time::Instant::now());
        assert!(http.github_spent("http://127.0.0.1:9/search/repositories?q=a"));
        assert!(!http.github_spent("http://127.0.0.1:9/repos/a/b"));
    }

    /// What a sign-in goes by, with the cache in between as it is in a client: a refusal
    /// is read ("not yet" is one), and no answer is the one from before. And past the
    /// cache, what is there now.
    #[test]
    #[cfg(feature = "net")]
    fn a_form_is_asked_each_time_and_a_page_past_the_cache_too() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for (n, talk) in listener.incoming().enumerate() {
                let mut talk = talk.unwrap();
                // To its end: a form can come in two parts, and closing with one of them
                // unread breaks the connection off, before the answer is read on Windows.
                let mut asked = Vec::new();
                let whole = |asked: &[u8]| asked.ends_with(if n < 2 { b"\r\n\r\na=b" } else { b"\r\n\r\n" });
                while !whole(&asked) {
                    let mut part = [0u8; 4096];
                    match talk.read(&mut part) {
                        Ok(length @ 1..) => asked.extend(&part[..length]),
                        _ => break,
                    }
                }
                let status = if n < 2 { "400 Bad Request" } else { "200 OK" };
                let body = format!("{{\"n\":{n}}}");
                let head = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                let _ = talk.write_all((head + &body).as_bytes());
            }
        });
        let dir = std::env::temp_dir().join(format!("crumpet-now-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ttl = std::time::Duration::from_secs(3600);
        let http: std::sync::Arc<dyn Http> =
            std::sync::Arc::new(CachedHttp::new(NetHttp::with_options(None, GITHUB_API, false), dir.clone(), ttl));
        for n in 0..2 {
            assert_eq!(http.ask_form(&format!("{at}/token"), "a=b").unwrap(), format!("{{\"n\":{n}}}"));
        }
        let page = format!("{at}/list.json");
        assert_eq!((http.get(&page).unwrap(), http.get(&page).unwrap()), ("{\"n\":2}".into(), "{\"n\":2}".into()));
        assert_eq!(Now(http).get(&page).unwrap(), "{\"n\":3}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Where a page leads on to an address that may not be asked, that one never is, even
    /// where it would lead back; and what was answered is kept, with where it was.
    #[test]
    #[cfg(feature = "net")]
    fn each_step_on_the_way_is_looked_at_before_it_is_asked() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let noted = asked.clone();
        std::thread::spawn(move || {
            for talk in listener.incoming() {
                let mut talk = talk.unwrap();
                let mut said = [0u8; 2048];
                let read = talk.read(&mut said).unwrap_or(0);
                let said = String::from_utf8_lossy(&said[..read]).to_string();
                let path = said.split_whitespace().nth(1).unwrap_or("").to_string();
                noted.lock().unwrap().push(path.clone());
                let answer = match path.as_str() {
                    "/out" => "HTTP/1.1 302 Found\r\nlocation: /router\r\ncontent-length: 0\r\n",
                    "/router" => "HTTP/1.1 302 Found\r\nlocation: /end\r\ncontent-length: 0\r\n",
                    "/on" => "HTTP/1.1 302 Found\r\nlocation: /end\r\ncontent-length: 0\r\n",
                    _ => "HTTP/1.1 200 OK\r\ncontent-length: 8\r\n",
                };
                let body = if path == "/end" { "one\ntwo\n" } else { "" };
                let _ = talk.write_all(format!("{answer}connection: close\r\n\r\n{body}").as_bytes());
            }
        });
        let dir = std::env::temp_dir().join(format!("crumpet-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let net = NetHttp::with_options(None, GITHUB_API, false);
        let http: std::sync::Arc<dyn Http> =
            std::sync::Arc::new(CachedHttp::new(net, dir.clone(), Duration::from_secs(3600)));
        let fits = |url: &str| !url.contains("router");
        assert!(http.get_only(&format!("{at}/out"), &fits).is_err());
        assert!(http.lands_only(&format!("{at}/out"), &fits).is_err());
        assert!(http.get_only(&format!("{at}/router"), &fits).is_err());
        assert!(http.get_only_now(&format!("{at}/out"), &fits, 100).is_err());
        assert_eq!(*asked.lock().unwrap(), ["/out", "/out", "/out"], "the router is never asked");
        assert_eq!(http.get_only_now(&format!("{at}/on"), &fits, 8).unwrap(), b"one\ntwo\n");
        assert!(http.get_only_now(&format!("{at}/on"), &fits, 7).is_err(), "more than was wanted");
        asked.lock().unwrap().clear();
        for _ in 0..2 {
            let (text, landed) = http.get_only(&format!("{at}/on"), &fits).unwrap();
            assert_eq!((text.as_str(), landed), ("one\ntwo\n", format!("{at}/end")));
            assert_eq!(http.lands_only(&format!("{at}/on"), &fits).unwrap(), format!("{at}/end"));
        }
        assert_eq!(asked.lock().unwrap().len(), 4, "asked once for the page and once for where it leads");
        // One kept by somebody less careful is no way round.
        assert!(http.get_only(&format!("{at}/on"), &|url| !url.contains("/end")).is_err());
        assert!(http.lands_only(&format!("{at}/on"), &|url| !url.contains("/end")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One that sends its answer a line at a time is not waited for for ever.
    #[test]
    #[cfg(feature = "net")]
    fn a_website_that_trickles_is_given_up_on() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            let (mut talk, _) = listener.accept().unwrap();
            let _ = talk.read(&mut [0u8; 2048]);
            let _ = talk.write_all(b"HTTP/1.1 200 OK\r\n");
            while talk.write_all(b"x-more: 1\r\n").is_ok() {
                std::thread::sleep(Duration::from_millis(300));
            }
        });
        let http = NetHttp::with_options(None, GITHUB_API, false);
        let began = std::time::Instant::now();
        assert!(http.lands_at(&at).is_err());
        assert!(began.elapsed() < ANSWER_DEADLINE * 2, "{:?}", began.elapsed());
    }

    /// Asked over plain http, an address on the internet is refused before anything
    /// is sent, and the person is told why.
    #[cfg(feature = "net")]
    #[test]
    fn plain_http_to_the_internet_is_refused() {
        let http = NetHttp::with_options(None, GITHUB_API, false);
        let refused = http.get("http://example.com/list.json").unwrap_err();
        assert!(matches!(&refused, Error::PlainHttp { host, .. } if host == "example.com"), "{refused:?}");
        assert!(refused.to_string().contains("plain http"), "{refused}");
    }
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Counting {
        calls: AtomicUsize,
        fail: std::sync::atomic::AtomicBool,
    }
    impl Http for Counting {
        fn get(&self, _url: &str) -> Result<String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.fail.load(Ordering::SeqCst) {
                Err(Error::Network("offline".into()))
            } else {
                Ok("{\"ok\":true}".to_string())
            }
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            unreachable!()
        }
    }

    #[test]
    fn encoding() {
        assert_eq!(url_encode("visual studio+code/bin"), "visual%20studio%2Bcode%2Fbin");
    }

    #[test]
    fn cache_serves_repeats_and_survives_outages() {
        let dir = std::env::temp_dir().join(format!("bilby-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let inner = std::sync::Arc::new(Counting { calls: AtomicUsize::new(0), fail: false.into() });

        let cache = CachedHttp::new(inner.clone(), dir.clone(), Duration::from_secs(3600));
        assert_eq!(cache.get("https://x/a").unwrap(), "{\"ok\":true}");
        assert_eq!(cache.get("https://x/a").unwrap(), "{\"ok\":true}");
        assert_eq!(inner.calls.load(Ordering::SeqCst), 1, "second call is served from disk");

        // Expired entry + network down: stale copy is returned.
        let expired = CachedHttp::new(inner.clone(), dir.clone(), Duration::ZERO);
        inner.fail.store(true, Ordering::SeqCst);
        assert_eq!(expired.get("https://x/a").unwrap(), "{\"ok\":true}");
        assert!(expired.get("https://x/never-seen").is_err());

        // A device that lost power while writing leaves an empty file: that is not an
        // answer, however new it is. It is asked for again, and a whole one kept.
        inner.fail.store(false, Ordering::SeqCst);
        let before = inner.calls.load(Ordering::SeqCst);
        let written: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|entry| entry.path()).collect();
        assert_eq!(written.len(), 1, "nothing half-written is left beside the answer: {written:?}");
        std::fs::write(&written[0], "").unwrap();
        assert_eq!(cache.get("https://x/a").unwrap(), "{\"ok\":true}");
        assert_eq!(inner.calls.load(Ordering::SeqCst), before + 1);
        assert_eq!(std::fs::read_to_string(&written[0]).unwrap(), "{\"ok\":true}");
        // And with the network down, an empty file is no stale answer to fall back on.
        std::fs::write(&written[0], "").unwrap();
        inner.fail.store(true, Ordering::SeqCst);
        assert!(expired.get("https://x/a").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_answer_given_for_want_of_a_new_one_is_known_as_one() {
        let dir = std::env::temp_dir().join(format!("crumpet-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let inner = std::sync::Arc::new(Counting { calls: AtomicUsize::new(0), fail: false.into() });
        for ttl in [Duration::ZERO, Duration::from_secs(3600)] {
            let cache = CachedHttp::new(inner.clone(), dir.clone(), ttl);
            assert!(!cache.stale("https://x/never-asked"));
            assert!(cache.kept("https://x/never-asked").is_none());
            inner.fail.store(false, Ordering::SeqCst);
            cache.get("https://x/a").unwrap();
            assert!(!cache.stale("https://x/a"));
            let day_ago = SystemTime::now() - Duration::from_secs(24 * 3600);
            let file = std::fs::File::options().write(true).open(cache.path_for("https://x/a")).unwrap();
            file.set_modified(day_ago).unwrap();
            inner.fail.store(true, Ordering::SeqCst);
            cache.get("https://x/a").unwrap();
            assert!(cache.stale("https://x/a"));
            assert!(cache.kept("https://x/a").is_some());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A server that sends a letter now and then is never quiet for long, and never done.
    #[cfg(feature = "net")]
    #[test]
    fn a_server_that_trickles_is_not_waited_for_all_day() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/x", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut talk in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let _ = talk.read(&mut [0u8; 2048]);
                    let _ = talk.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 300\r\n\r\n");
                    while talk.write_all(b" ").is_ok() {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                });
            }
        });
        let http = NetHttp::with_options(None, "https://api.invalid", false);
        let begun = std::time::Instant::now();
        std::thread::scope(|scope| {
            let asked = [
                scope.spawn(|| http.get_if_changed(&at, None, None, 1 << 20).is_err()),
                scope.spawn(|| http.get_if_changed(&at, None, None, 64 << 20).is_err()),
                scope.spawn(|| http.ask_form(&at, "a=b").is_err()),
                scope.spawn(|| http.get_signed(&at, "Bearer x").is_err()),
            ];
            asked.into_iter().for_each(|asked| assert!(asked.join().unwrap()));
        });
        assert!(begun.elapsed() < Duration::from_secs(60));
    }

    /// A folder of kept answers, among them what must stay: only answers go, and only old
    /// ones.
    #[test]
    fn old_answers_are_dropped_and_nothing_else_is() {
        let dir = std::env::temp_dir().join(format!("crumpet-old-answers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let month = Duration::from_secs(30 * 24 * 60 * 60);
        assert_eq!(forget_older_than(&dir, month), 0, "no folder yet");
        let inner = std::sync::Arc::new(Counting { calls: AtomicUsize::new(0), fail: false.into() });
        let cache = CachedHttp::new(inner, dir.clone(), Duration::from_secs(3600));
        let answer = |url: &str| {
            cache.get(url).unwrap();
            cache.path_for(url)
        };
        let (old, new, asked_again) = (answer("https://x/old"), answer("https://x/new"), answer("https://x/again"));
        let left = old.with_extension("part");
        let others = [
            "app-flathub-org.example.App.png",
            "x.json",
            "library.json",
            "0123456789abcdef0123456789abcdef",
            "zz23456789abcdef0123456789abcdef.json",
        ]
        .map(|name| dir.join(name));
        for file in others.iter().chain([&left]) {
            std::fs::write(file, "x").unwrap();
        }
        // A folder named as an answer is, with something in it.
        let folder = dir.join("fedcba9876543210fedcba9876543210.json");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("kept"), "x").unwrap();
        for file in others.iter().chain([&old, &left, &asked_again]) {
            let long_ago = SystemTime::now() - month - Duration::from_secs(60);
            std::fs::OpenOptions::new().write(true).open(file).unwrap().set_modified(long_ago).unwrap();
        }
        // Wanted again: written anew, and as good as new.
        cache.get("https://x/again").unwrap();
        assert_eq!(forget_older_than(&dir, month), 2);
        assert!(!old.exists() && !left.exists() && new.exists() && asked_again.exists());
        assert!(others.iter().all(|file| file.exists()) && folder.join("kept").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
