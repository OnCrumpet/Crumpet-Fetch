//! Signing in to a store for a TV from any other device: by scanning a code, or by
//! typing one.
//!
//! Scanning needs a camera. For whoever has none at hand, or sits at a computer, the TV
//! also shows the address of the same small page ([`crate::sealed::PAGE`]) and sixteen
//! letters to type into it. Both lead to the same place: the page, a key of this TV's
//! alone, and the TV's own address on the home network. See `sealed` for what the page does
//! with them and what that rests on.
//!
//! **What the sixteen letters hold** (80 bits, the first letter first, five bits a letter):
//!
//! | bits | what |
//! |---|---|
//! | 3 | which sign-in ([`What`]) |
//! | 2 | which kind of home address: 0 `192.168.x.x`, 1 `172.16.x.x` to `172.31.x.x`, 2 `10.x.x.x` |
//! | 10 | the port, counted from `PORTS` |
//! | 16, 20 or 24 | the rest of the address |
//! | 44, 40 or 36 | the secret |
//! | 5 | a check, so that a slip of the finger is said at once |
//!
//! The key that seals, and the place on the TV that is asked for, are both worked out from
//! all of it with PBKDF2 (`ROUNDS` rounds of HMAC-SHA-256), by the TV and by the page.
//!
//! **How strong that is, said plainly.** The scanned code holds 256 random bits, this one
//! 36 to 44. Someone on the home network who keeps what goes by has the sealed words and
//! the address they went to, and can try secrets against them for as long as they like. Each
//! try costs the rounds, so one fast graphics card needs years for a `192.168`
//! address, most of a year for a `172` one and a few weeks for a `10` one (reckoned, not
//! tried), and what it would find is a one-time code that was used a moment after it was
//! sent. Finding it within the ten minutes that the code is good takes thousands of cards.
//!
//! That last comfort is not there for a key ([`What::Streaming`]) or the password of a server
//! ([`What::Server`]): those stay good (`What::lasts`). Scanned, they are sealed to a public
//! key of the TV's, and nothing that goes by or stays behind opens them (see `sealed`). Sixteen
//! letters have no room for one, so typed they are sealed with the key made of the letters:
//!
//! - What the history of the phone or computer keeps is the page's address with nothing after
//!   it, for the letters are typed into a box, and the TV's address with the place asked for
//!   and the sealed words. No key is in there. But it is the same that goes by on the network,
//!   so secrets can be tried against it at the same cost, and for as long as the history is
//!   kept.
//! - So for these two the scanned code is the safer of the two ways, by far at a `10` address.
//!
//! The key can be renewed at Movie of the Night and only looks up what is on where. The
//! password goes to the server next, and to one at a plain `http` address it goes over the
//! same network unsealed, which no sealing here can mend.
//!
//! Somebody guessing at the TV itself is hung up on after a few tries (`handoff`).
//!
//! **Steam** needs none of that: its sign-in is approved in Steam's own app, at an address
//! of Steam's with a number in it (`https://s.team/q/1/<number>`), and nothing of the
//! person's comes back to the TV this way. The letters hold that number itself
//! ([`steams_code`]), so the page opens Steam's address with nobody asked in between: somebody
//! on the home network who could answer in the TV's place would have the person approve a
//! stranger's sign-in.

use crate::handoff::{self, Handoff, Page};
use crate::sealed::Seal;
use crate::{epic_account, gog_account};
use crumpet_fetch::watch::streaming;
use sha2::{Digest, Sha256};
use std::net::{IpAddr, Ipv4Addr};

/// The first port a typed code can name; it can name the 1024 from here on.
const PORTS: u16 = 49152;

/// Rounds of PBKDF2. The page's script has the same number.
const ROUNDS: u32 = 210_000;

/// What PBKDF2 is salted with: the same for all, since a code is made for one sign-in.
const SALT: &[u8] = b"crumpet-market typed sign-in"; // (not shown)

/// The letters of a typed code: no I, L, O or U, which are taken for others.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Which store is signed in to, or what else is easier typed on another device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Gog,
    Epic,
    Amazon,
    /// The person's own key for where movies and TV shows can be watched (`watch::streaming`).
    Streaming,
    /// Where their own media server is, and who they are there ([`OwnServer`]).
    Server,
}

/// What the page sends of a media server. The name and the password are empty where the
/// person gave only the address: Jellyfin then has a code of its own to type.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OwnServer {
    pub address: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub password: String,
}

impl OwnServer {
    /// Out of what came; `None` for what is none.
    pub fn of(answer: &str) -> Option<OwnServer> {
        let mut said: OwnServer = serde_json::from_str(answer).ok()?;
        said.address = said.address.trim().to_string();
        said.name = said.name.trim().to_string();
        let sane = |text: &str| text.len() <= 300 && !text.chars().any(char::is_control);
        (!said.address.is_empty() && [&said.address, &said.name, &said.password].into_iter().all(|text| sane(text)))
            .then_some(said)
    }
}

// (By hand, so that no log ever holds the password.)
impl std::fmt::Debug for OwnServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnServer").field("address", &self.address).finish_non_exhaustive()
    }
}

/// What a typed code for Steam begins with, where the others have [`What::number`].
const STEAM: u128 = 3;

impl What {
    fn number(self) -> u8 {
        match self {
            What::Gog => 0,
            What::Epic => 1,
            What::Amazon => 2,
            // (3 is Steam's.)
            What::Streaming => 4,
            What::Server => 5,
        }
    }

    /// Its name in the address the page is opened with.
    fn name(self) -> &'static str {
        match self {
            What::Gog => "gog",             // (not shown)
            What::Epic => "epic",           // (not shown)
            What::Amazon => "amazon",       // (not shown)
            What::Streaming => "streaming", // (not shown)
            What::Server => "server",       // (not shown)
        }
    }

    /// Does what the phone sends stay good for long after? Then it is sealed so that nothing in
    /// the phone's history opens it ([`Seal::lasting`]). The page's script says the same of each.
    fn lasts(self) -> bool {
        match self {
            // (A one-time code, used up a moment later.)
            What::Gog | What::Epic | What::Amazon => false,
            What::Streaming | What::Server => true,
        }
    }

    /// What came from the phone, as the store's own sign-in window would have handed it
    /// back; `None` for what is no answer of that store's.
    fn answer(self, seal: &Seal, words: &str) -> Option<String> {
        match self {
            What::Gog => gog_account::code_of(&serde_json::json!({ "code": words }).to_string()),
            What::Epic => epic_account::code_of(words),
            What::Amazon => {
                let (serial, verifier) = amazon(seal.key()?);
                let line = serde_json::json!({ "code": words, "serial": serial, "verifier": verifier }).to_string();
                crate::amazon_account::signed_in(&line).map(|_| line)
            }
            What::Streaming => Some(words.trim().to_string()).filter(|key| streaming::looks_like_a_key(key)),
            What::Server => OwnServer::of(words).and_then(|said| serde_json::to_string(&said).ok()),
        }
    }
}

/// What Amazon is told of this device and what its one-time code is good with
/// (`amazon_account::SignedIn`), worked out from the key: the page needs them too, to open
/// Amazon's sign-in, and only the key is in the code.
fn amazon(key: &[u8; 32]) -> (String, String) {
    let of = |name: &str| {
        let mut hash = Sha256::new();
        hash.update(name.as_bytes());
        hash.update(key);
        crumpet_fetch::http::hex(&hash.finalize())
    };
    (of("crumpet amazon serial\n")[..32].to_uppercase(), of("crumpet amazon verifier\n"))
    // (not shown)
}

/// A code to type, taken apart or put together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Typed(u128);

impl Typed {
    /// `None` for an address no home network has: the page would refuse it.
    fn new(what: What, ip: Ipv4Addr, port: u16, secret: u64) -> Option<Typed> {
        let [a, b, c, d] = ip.octets();
        let low = u128::from(u32::from_be_bytes([0, b, c, d]));
        let (kind, size, rest) = match (a, b) {
            (192, 168) => (0u128, 16, low & 0xffff),
            (172, 16..=31) => (1, 20, low & 0xf_ffff),
            (10, _) => (2, 24, low),
            _ => return None,
        };
        let port = port.checked_sub(PORTS).filter(|port| *port < 1024)?;
        let room = 60 - size;
        let mut value = u128::from(what.number());
        value = value << 2 | kind;
        value = value << 10 | u128::from(port);
        value = value << size | rest;
        value = value << room | (u128::from(secret) & ((1 << room) - 1));
        Some(Typed(value << 5 | u128::from(check(value))))
    }

    /// As shown: four groups of four.
    fn shown(self) -> String {
        let mut text = String::new();
        for place in 0..16 {
            if place > 0 && place % 4 == 0 {
                text.push('-');
            }
            text.push(LETTERS[(self.0 >> (75 - 5 * place) & 31) as usize] as char);
        }
        text
    }

    /// The key, and the place on the TV that is asked for.
    fn made_of(self) -> ([u8; 32], [u8; 16]) {
        let mut key = [0u8; 32];
        pbkdf2::pbkdf2_hmac::<Sha256>(&self.0.to_be_bytes()[6..], SALT, ROUNDS, &mut key);
        let mut hash = Sha256::new();
        hash.update(b"crumpet place\n"); // (not shown)
        hash.update(key);
        let mut place = [0u8; 16];
        place.copy_from_slice(&hash.finalize()[..16]);
        (key, place)
    }
}

/// The letters that stand for Steam's address `https://s.team/q/<version>/<number>`: 3 bits
/// that say Steam, 4 of the version, 64 of the number, 4 of nothing and the check. `None` for
/// any other address: then there is only Steam's own code to scan.
pub fn steams_code(address: &str) -> Option<String> {
    let (version, number) = address.strip_prefix("https://s.team/q/")?.split_once('/')?; // (not shown)
    let (version, number): (u8, u64) = (version.parse().ok()?, number.parse().ok()?);
    // (Only what is written the very same way again.)
    if version > 15 || address != steams_address(version, number) {
        return None;
    }
    let value = STEAM << 72 | u128::from(version) << 68 | u128::from(number) << 4;
    Some(Typed(value << 5 | u128::from(check(value))).shown())
}

fn steams_address(version: u8, number: u64) -> String {
    format!("https://s.team/q/{version}/{number}") // (not shown)
}

fn check(value: u128) -> u8 {
    Sha256::digest(&(value << 5).to_be_bytes()[6..])[0] >> 3
}

/// Would the page send to this address (`onHomeNetwork` in its `seal.js`)?
fn reached_by_the_page(ip: IpAddr) -> bool {
    match ip {
        // (Under test this machine plays the TV.)
        IpAddr::V4(v4) => v4.is_private() || (cfg!(test) && v4.is_loopback()),
        IpAddr::V6(v6) => v6.segments()[0] & 0xff00 == 0xfd00 || v6.segments()[0] & 0xff00 == 0xfc00,
    }
}

/// What a phone or a computer sent, once it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    /// The store's answer, as its sign-in window would have handed it back.
    Answer(String),
    /// Something this TV's key did not seal, or no answer of that store's. Passed over: the
    /// real one may yet come.
    MadeUp,
}

/// A sign-in waited for from another device; dropping it stops the waiting.
pub struct FromPhone {
    what: What,
    address: String,
    scanned: (Seal, Handoff),
    typed: Option<(Seal, Handoff, String)>,
}

impl FromPhone {
    /// Start waiting, at this device's address on its network. `language` is the person's,
    /// for the page; `look` and `done` are what the TV's own answers say ("Scan the code on
    /// your TV to sign in.", "Sent. Look at your TV."). Takes a moment: call it off the
    /// interface's thread.
    pub fn start(what: What, language: &str, look: &str, done: &str) -> std::io::Result<FromPhone> {
        let ip = handoff::own_address().ok_or_else(|| std::io::Error::other("no network"))?; // (not shown)
        FromPhone::start_on(ip, what, language, look, done)
    }

    /// The same, at this one address of the device's.
    pub fn start_on(ip: IpAddr, what: What, language: &str, look: &str, done: &str) -> std::io::Result<FromPhone> {
        let page = Page { what: look.to_string(), send: String::new(), done: done.to_string(), sealed: true };
        // The page sends only to a home network's address: from anywhere else no code, scanned
        // or typed, would bring anything back.
        if !reached_by_the_page(ip) {
            return Err(std::io::Error::other("no home network")); // (not shown)
        }
        let seal = if what.lasts() { Seal::lasting(what.name()) } else { Seal::new() };
        let seal = seal.map_err(|e| std::io::Error::other(e.to_string()))?;
        let waiting = handoff::start_on(ip, page.clone())?;
        let address = seal.address(waiting.url().trim_start_matches("http://"), what.name(), language);
        let typed = type_in(ip, what, &page);
        Ok(FromPhone { what, address, scanned: (seal, waiting), typed })
    }

    /// What to draw as a code to scan.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// What to type into the page. `None` where this device's address is not one a home
    /// network has.
    pub fn code(&self) -> Option<&str> {
        self.typed.as_ref().map(|(_, _, code)| code.as_str())
    }

    /// What came, if something has.
    pub fn take(&self) -> Option<Sent> {
        let scanned = Some((&self.scanned.0, &self.scanned.1));
        let typed = self.typed.as_ref().map(|(seal, waiting, _)| (seal, waiting));
        let (seal, sent) = [scanned, typed].into_iter().flatten().find_map(|(seal, w)| Some((seal, w.take()?)))?;
        let answer = seal.open(&sent).and_then(|words| self.what.answer(seal, &words));
        Some(answer.map_or(Sent::MadeUp, Sent::Answer))
    }
}

/// Wait at a port a typed code can name. `None` where that cannot be done: the code to
/// scan is there all the same.
fn type_in(ip: IpAddr, what: What, page: &Page) -> Option<(Seal, Handoff, String)> {
    let IpAddr::V4(v4) = ip else { return None };
    // (Some ports are in use by others: a few are tried.)
    (0..40).find_map(|_| {
        let mut random = [0u8; 10];
        getrandom::fill(&mut random).ok()?;
        let port = PORTS + u16::from_be_bytes([random[8], random[9]]) % 1024;
        let typed = Typed::new(what, v4, port, u64::from_be_bytes(random[..8].try_into().ok()?))?;
        // (The port first: working out the key takes a moment.)
        let listener = std::net::TcpListener::bind((ip, port)).ok()?;
        let (key, place) = typed.made_of();
        let waiting = handoff::serve_at(listener, crumpet_fetch::http::hex(&place), page.clone()).ok()?;
        Some((Seal::from_key(key), waiting, typed.shown()))
    })
}

/// What the page does with a code that was typed into it, done here instead of in a
/// browser: where the browser would be sent, with `words` sealed. For trying the exchange
/// without a phone, as tests do. `None` for what is no code.
pub fn as_the_page_would(code: &str, words: &str) -> Option<String> {
    let mut value = 0u128;
    let mut letters = 0;
    for letter in code.bytes().filter(|b| *b != b'-') {
        value = value << 5 | LETTERS.iter().position(|known| *known == letter)? as u128;
        letters += 1;
    }
    if letters != 16 || check(value >> 5) != (value & 31) as u8 {
        return None;
    }
    if value >> 77 == STEAM {
        return (value >> 5 & 15 == 0).then(|| steams_address((value >> 73 & 15) as u8, (value >> 9) as u64));
    }
    let (kind, port) = (value >> 75 & 3, PORTS + (value >> 65 & 1023) as u16);
    let rest = |size: u32| (value >> (65 - size) & ((1 << size) - 1)) as u32;
    let ip = match kind {
        0 => Ipv4Addr::from(0xc0a8_0000 | rest(16)),
        1 => Ipv4Addr::from(0xac10_0000 | rest(20)),
        2 => Ipv4Addr::from(0x0a00_0000 | rest(24)),
        _ => return None,
    };
    let (key, place) = Typed(value).made_of();
    let to = format!("http://{ip}:{port}/{}", crumpet_fetch::http::hex(&place)); // (not shown)
    Some(format!("{to}?d={}", Seal::from_key(key).sealed(words)?))
}

#[cfg(test)]
mod tests;
