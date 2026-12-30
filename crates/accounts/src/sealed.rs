//! A few words sent from a phone to the TV, sealed with a key shown only on the TV.
//!
//! Typing on a phone (`handoff`) sends what is typed over the home network as it is,
//! which is why it is never used for a password. A store's sign-in needs better: the
//! one-time code a sign-in ends with is a way into the account for whoever reads it
//! first.
//!
//! So the code is sealed on the phone before it travels:
//!
//! 1. The TV makes a key (256 random bits) and shows a QR code for a small page kept
//!    on the web for Crumpet Market (GitHub Pages: [`PAGE`]), with the key and the TV's own
//!    address on the home network after the `#` of the page's address. A browser
//!    keeps what comes after `#` to itself: it is not sent to the page's server, nor
//!    to anyone.
//! 2. The page is static and does one thing: it seals what the person gives it with
//!    that key (AES-256-GCM, in the browser) and sends the phone's browser on to the
//!    TV's address with the sealed words. It comes over https, so nobody between the
//!    phone and the web can change what it does.
//! 3. The TV opens what arrived with the key it made. Someone on the home network
//!    sees the sealed words go by, and the address they went to; without the key
//!    they can neither read them nor make others the TV would take.
//!
//! **What stays good for long is sealed another way.** A store's code is used once, moments
//! later. The person's key for a service and the password of their media server are not, and
//! the phone keeps the addresses it went to: the page's own, with the key in it, and the TV's
//! with the sealed words. Together those two would open the words for whoever reads the
//! phone's history, or a copy of it on another device. So for those ([`Seal::lasting`]) the
//! code holds no key that opens anything:
//!
//! 1. The TV makes a pair of keys for this one time (P-256) and shows the public one, `p=` in
//!    place of `k=`. The private one never leaves the TV's memory and goes when the waiting ends.
//! 2. The page makes a pair of its own, works out a key from its private and the TV's public
//!    one (ECDH, then HKDF-SHA-256 over both public keys and which kind this is), seals with
//!    that and sends its public key in front of the sealed words. Its private one is never
//!    written down and goes with the page.
//! 3. The TV works out the same key from its private and the page's public one.
//!
//! Each kind is taken in its own way only: a TV that waits for a password does not open what
//! was sealed with a key out of a code, and the page refuses a code of the wrong sort.
//!
//! What this rests on, and where it ends, said plainly:
//!
//! - For a store's sign-in, the key is in the code on the TV's screen, and so with anyone
//!   who sees or photographs that screen, and afterwards it may be in the phone's own
//!   history of pages. (The page takes it out of its address as soon as it has read it, but
//!   a browser may have written it down by then.) Someone who has the key and the sealed words
//!   can read the code. (It is used once, moments later, and is then of no use.)
//! - For what stays good for long, neither the code on the screen nor both addresses in the
//!   history open anything, then or later. The TV's public key is "public" by name only: it is
//!   shown on the screen and nowhere else, and that is how the TV knows that the words come
//!   from somebody who saw the code. So whoever photographs the screen while it waits, and is
//!   on the home network, can still not read what the person sends, but can send words of
//!   their own in the person's place: their own server, say.
//! - The page is the page in Crumpet Market's repository: served from there over https, and
//!   short enough to read. Whoever can change that repository's main branch, or how
//!   it is published, can change the page.
//! - The page cannot tell a TV from something else at a home-network address. A
//!   link made up by someone on the same network, with their own key, would hand
//!   them the words: which is why the page tells the person to go on only if they
//!   have just scanned the code from their own TV, and sends only to addresses on a
//!   home network, never out to the internet.
//! - What the TV answers the phone with afterwards ("Sent") travels as it is.
//! - Sixteen typed letters (`phone`) have no room for a public key: what is typed is sealed
//!   with a key worked out from them, whichever kind it is. What that leaves is said there.
//!
//! [The sealing and opening were tried against a browser's own (WebCrypto): with a key in
//! the code on 2026-12-05, with the page's script run by Node, and with a pair of keys on
//! 2026-12-29, with Node and with the page itself in Chromium. Not tried with a phone.]

use aes_gcm::aead::{Aead, KeyInit};
use crumpet_fetch::error::{Error, Result};
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, SecretKey};
use sha2::Sha256;

/// The page that does the sealing, on the web for Crumpet Market.
pub const PAGE: &str = "https://oncrumpet.github.io/Crumpet-Market/signin/"; // (not shown)

/// The most that is opened: a sign-in's code is a few hundred letters.
const MOST: usize = 4096;

/// How long a public key is as it travels: a 4, and the two halves of the point. (Written
/// whole because that is the form every browser reads.)
const POINT: usize = 65;

/// What HKDF is salted with. The number at its end is for the day the way of sealing changes;
/// the page's script has the same.
const SALT: &[u8] = b"crumpet-market sealed to a TV, 1"; // (not shown)

/// What one sign-in's answer is opened with, made on the TV. What the page needs of it is
/// shown only on the TV's screen.
pub struct Seal {
    with: With,
}

enum With {
    /// The key itself, which the code holds too: for what is used once, moments later.
    Key([u8; 32]),
    /// A pair of keys, of which the code holds the public one: for what stays good. `what` is
    /// the only kind it opens. (The private one is wiped from memory when this is let go of.)
    Pair { secret: SecretKey, what: &'static str },
}

impl Seal {
    /// A new key, from the system's own randomness.
    pub fn new() -> Result<Seal> {
        Ok(Seal::from_key(random()?))
    }

    /// A new pair of keys, for `what` (as in [`Seal::address`]) and nothing else: what is
    /// sealed for it can be read with nothing that the code or the phone's history holds.
    pub fn lasting(what: &'static str) -> Result<Seal> {
        Ok(Seal { with: With::Pair { secret: one_time()?, what } })
    }

    /// A key that was worked out, not made up here (see `phone`).
    pub(crate) fn from_key(key: [u8; 32]) -> Seal {
        Seal { with: With::Key(key) }
    }

    /// The key that is in the code; `None` where the code holds only a public one.
    pub(crate) fn key(&self) -> Option<&[u8; 32]> {
        match &self.with {
            With::Key(key) => Some(key),
            With::Pair { .. } => None,
        }
    }

    /// The address to show as a QR code: the page, and after its `#` what the page
    /// needs, which no server is sent. `to` is where on the home network the sealed
    /// words go (`192.168.1.20:41234/<secret>`), `what` which sign-in this is
    /// (`gog`, `epic`, `amazon`, `streaming`, `server`), `language` the person's, for the
    /// page's own words.
    pub fn address(&self, to: &str, what: &str, language: &str) -> String {
        let key = match &self.with {
            With::Key(key) => format!("k={}", encode(key)), // (not shown)
            With::Pair { secret, .. } => format!("p={}", encode(&point(secret))), // (not shown)
        };
        format!("{PAGE}#to={to}&{key}&s={what}&l={language}")
    }

    /// Open what the phone sent, as text a web address can carry: a nonce (12 bytes) and the
    /// sealed words, and before them the page's public key where this is a pair. `None` for
    /// anything that was not sealed for this: something made up on the network, cut short,
    /// changed on the way, or sealed the other way.
    pub fn open(&self, sent: &str) -> Option<String> {
        if sent.len() > MOST * 2 {
            return None;
        }
        let bytes = decode(sent)?;
        if bytes.len() > MOST {
            return None;
        }
        match &self.with {
            With::Key(key) => opened(key, &bytes),
            With::Pair { secret, what } => {
                let (page, sealed) = bytes.split_at_checked(POINT)?;
                // (Refused here if it is no point of the curve: anything else could be made to
                // tell something of the private key.)
                let theirs = PublicKey::from_sec1_bytes(page).ok()?;
                opened(&agreed(secret, &theirs, what, &point(secret), page)?, sealed)
            }
        }
    }

    /// Seal words for this as the page does, for trying the exchange without a browser: the
    /// TV only opens.
    pub(crate) fn sealed(&self, words: &str) -> Option<String> {
        match &self.with {
            With::Key(key) => Some(encode(&seal(key, words, random().ok()?)?)),
            With::Pair { secret, what } => seal_to(&point(secret), what, words, &one_time().ok()?, random().ok()?),
        }
    }
}

/// Bytes nobody can guess, from the system.
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| Error::Unsupported(format!("No randomness to be had: {e}")))?;
    Ok(bytes)
}

/// A private key for one time.
fn one_time() -> Result<SecretKey> {
    // (One number in four billion is too large to be a key of this curve: then the next.)
    loop {
        if let Ok(secret) = SecretKey::from_slice(&random::<32>()?) {
            return Ok(secret);
        }
    }
}

/// The public key that goes with a private one, as it travels.
fn point(secret: &SecretKey) -> Vec<u8> {
    secret.public_key().to_sec1_point(false).as_bytes().to_vec()
}

/// The key both sides work out, each from its own private and the other's public key. Which
/// kind this is and both public keys are worked into it: words sealed for one kind, or for
/// another TV, do not open as these.
fn agreed(ours: &SecretKey, theirs: &PublicKey, what: &str, tv: &[u8], page: &[u8]) -> Option<[u8; 32]> {
    let mut key = [0u8; 32];
    let info = [what.as_bytes(), b"\n", tv, page].concat();
    ours.diffie_hellman(theirs).extract::<Sha256>(Some(SALT)).expand(&info, &mut key).ok()?;
    Some(key)
}

fn opened(key: &[u8; 32], bytes: &[u8]) -> Option<String> {
    let (nonce, sealed) = bytes.split_at_checked(12)?;
    let nonce: [u8; 12] = nonce.try_into().ok()?;
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(key).ok()?;
    let plain = cipher.decrypt((&nonce).into(), sealed).ok()?;
    String::from_utf8(plain).ok()
}

/// The nonce and the sealed words, as `seal` in the page's script makes them.
fn seal(key: &[u8; 32], words: &str, nonce: [u8; 12]) -> Option<Vec<u8>> {
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(key).ok()?;
    let sealed = cipher.encrypt((&nonce).into(), words.as_bytes()).ok()?;
    Some([&nonce[..], &sealed].concat())
}

/// What `sealTo` in the page's script makes for the TV whose public key is `tv`. `None` where
/// that is no key.
fn seal_to(tv: &[u8], what: &str, words: &str, ours: &SecretKey, nonce: [u8; 12]) -> Option<String> {
    let page = point(ours);
    let key = agreed(ours, &PublicKey::from_sec1_bytes(tv).ok()?, what, tv, &page)?;
    Some(encode(&[page, seal(&key, words, nonce)?].concat()))
}

/// What the page does with an address like the one [`Seal::address`] makes, done here
/// instead of in a browser: where the phone's browser would be sent with `words`
/// sealed (`http://<the TV>/<secret>?d=<sealed words>`). For trying the exchange
/// without a phone, as tests do; Crumpet Market itself never seals, it only opens. `None` for
/// an address that is not such a one.
pub fn as_the_page_would(address: &str, words: &str) -> Option<String> {
    let kept = address.strip_prefix(PAGE)?.strip_prefix('#')?;
    let part = |name: &str| kept.split('&').find_map(|pair| pair.strip_prefix(name));
    let sealed = match (part("k="), part("p=")) {
        (Some(key), None) => Seal::from_key(decode(key)?.try_into().ok()?).sealed(words)?,
        (None, Some(tv)) => seal_to(&decode(tv)?, part("s=")?, words, &one_time().ok()?, random().ok()?)?,
        _ => return None,
    };
    Some(format!("http://{}?d={sealed}", part("to=")?))
}

/// The letters a web address can carry bytes in ("base64url", without padding).
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 4 / 3 + 3);
    for chunk in bytes.chunks(3) {
        let n = u32::from(chunk[0]) << 16
            | u32::from(*chunk.get(1).unwrap_or(&0)) << 8
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for (place, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if place <= chunk.len() {
                text.push(LETTERS[(n >> shift & 63) as usize] as char);
            }
        }
    }
    text
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let (mut held, mut bits) = (0u32, 0u32);
    for letter in text.bytes() {
        let value = LETTERS.iter().position(|known| *known == letter)? as u32;
        held = held << 6 | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits & 0xff) as u8);
        }
    }
    // What is left over must be nothing: a text cut short, or padded with something, is not one.
    (bits < 6 && held & ((1 << bits) - 1) == 0).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_phone_seals_only_this_tv_opens() {
        let seal = Seal::new().unwrap();
        let sent = seal.sealed("one-time-code_123").unwrap();
        assert_eq!(seal.open(&sent).as_deref(), Some("one-time-code_123"));
        // Another TV's key, a letter changed on the way, cut short, or made up.
        assert_eq!(Seal::new().unwrap().open(&sent), None);
        let mut changed = sent.clone().into_bytes();
        let last = changed.len() - 1;
        changed[last] = if changed[last] == b'A' { b'B' } else { b'A' };
        assert_eq!(seal.open(&String::from_utf8(changed).unwrap()), None);
        assert_eq!(seal.open(&sent[..sent.len() - 4]), None);
        for made_up in ["", "AAAA", "not sealed at all", "../../etc", &"A".repeat(10_000)] {
            assert_eq!(seal.open(made_up), None, "{made_up:.20}");
        }
        // Two keys are never the same, nor two sealings of the same words.
        assert_ne!(Seal::new().unwrap().key(), Seal::new().unwrap().key());
        assert_ne!(seal.sealed("one-time-code_123").unwrap(), sent);
    }

    /// What the page's own script made (Crumpet Market's `site/signin/seal.js`, run by
    /// Node, whose sealing is the same a browser's is) with keys and nonces kept for this
    /// alone: the TV opens it. `tests/fixtures/signin-vector.json` is a copy of the
    /// page's `site/signin/vector.json`, which its check (`check.mjs`) holds the script
    /// to. If the two sides ever stop agreeing, this is where it shows.
    #[test]
    fn what_the_pages_script_seals_is_opened() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/signin-vector.json");
        let vector: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let said = |name: &str| vector[name].as_str().unwrap().to_string();
        let key: [u8; 32] = decode(&said("key")).unwrap().try_into().unwrap();
        assert_eq!(Seal::from_key(key).open(&said("sealed")), Some(said("words")));
        let nonce: [u8; 12] = decode(&said("nonce")).unwrap().try_into().unwrap();
        assert_eq!(encode(&seal(&key, &said("words"), nonce).unwrap()), said("sealed"));

        // And between two pairs of keys.
        let said = |name: &str| vector["lasting"][name].as_str().unwrap().to_string();
        let secret = |name: &str| SecretKey::from_slice(&decode(&said(name)).unwrap()).unwrap();
        assert_eq!(said("what"), "server");
        let tv = Seal { with: With::Pair { secret: secret("tv_secret"), what: "server" } };
        assert!(tv.address("to", "server", "en").contains(&format!("&p={}&", said("tv_point"))));
        assert_eq!(tv.open(&said("sealed")), Some(said("words")));
        let nonce: [u8; 12] = decode(&said("nonce")).unwrap().try_into().unwrap();
        let point = decode(&said("tv_point")).unwrap();
        let made = seal_to(&point, "server", &said("words"), &secret("page_secret"), nonce).unwrap();
        assert_eq!(made, said("sealed"));
    }

    #[test]
    fn what_stays_good_is_opened_by_the_tv_it_was_sealed_for_and_as_that_kind_alone() {
        let tv = Seal::lasting("server").unwrap();
        let address = tv.address("192.168.1.20:41234/00ff", "server", "en");
        let onward = as_the_page_would(&address, "the words").unwrap();
        let sent = onward.strip_prefix("http://192.168.1.20:41234/00ff?d=").unwrap();
        assert_eq!(tv.open(sent).as_deref(), Some("the words"));
        // Another TV, or one that waits for the other kind with the very same keys.
        assert_eq!(Seal::lasting("server").unwrap().open(sent), None);
        let With::Pair { secret, .. } = &tv.with else { panic!("not a pair of keys") };
        assert_eq!(Seal { with: With::Pair { secret: secret.clone(), what: "streaming" } }.open(sent), None);
        // Somebody who saw where the words go, but not the code: they have the public key of
        // the page, and seal to that, or to one of their own.
        let page = decode(sent).unwrap()[..POINT].to_vec();
        for guess in [page, point(&one_time().unwrap())] {
            let theirs = seal_to(&guess, "server", "my words", &one_time().unwrap(), [1; 12]).unwrap();
            assert_eq!(tv.open(&theirs), None);
        }
        // No two alike.
        assert_ne!(address, Seal::lasting("server").unwrap().address("192.168.1.20:41234/00ff", "server", "en"));
        assert_ne!(as_the_page_would(&address, "the words").unwrap(), onward);
    }

    /// The code for a one-time answer holds a key, the other holds none, and neither TV opens
    /// what was sealed the other way: not with a key of somebody's own, nor with one taken out of
    /// what the code shows.
    #[test]
    fn a_tv_opens_only_what_was_sealed_its_own_way() {
        let (store, lasting) = (Seal::new().unwrap(), Seal::lasting("server").unwrap());
        assert!(store.key().is_some() && lasting.key().is_none());
        let With::Pair { secret, .. } = &lasting.with else { panic!("not a pair of keys") };
        let shown = point(secret);
        for key in [*store.key().unwrap(), shown[1..33].try_into().unwrap(), shown[33..].try_into().unwrap()] {
            let bare = seal(&key, "words", [7; 12]).unwrap();
            assert_eq!(lasting.open(&encode(&bare)), None);
            // The same behind a public key, which is where this TV looks for sealed words.
            for page in [shown.clone(), point(&one_time().unwrap())] {
                assert_eq!(lasting.open(&encode(&[page, bare.clone()].concat())), None);
            }
        }
        assert_eq!(store.open(&lasting.sealed("words").unwrap()), None);
        // A code with both, or with neither, is one the page refuses.
        let (with_key, with_point) = (store.address("x", "gog", "en"), lasting.address("x", "server", "en"));
        let point = with_point.split('&').find(|part| part.starts_with("p=")).unwrap();
        assert!(!with_key.contains("&p=") && !with_point.contains("k="), "{with_key} {with_point}");
        assert_eq!(as_the_page_would(&format!("{with_key}&{point}"), "words"), None);
        assert_eq!(as_the_page_would(&with_point.replace(point, "l=en"), "words"), None);
    }

    /// Somebody who has the two addresses a phone's history keeps, the page's and the TV's: they
    /// try every 32 bytes in them as the key, and as what the two sides would have agreed on.
    fn opened_out_of_the_history(page: &str, onward: &str, what: &str) -> Option<String> {
        let shown = page.split('&').find_map(|part| part.strip_prefix("k=").or(part.strip_prefix("p=")));
        let shown = decode(shown?)?;
        let sent = decode(onward.split_once("?d=")?.1)?;
        let info = [what.as_bytes(), b"\n", &shown, &sent[..sent.len().min(POINT)]].concat();
        shown.windows(32).chain(sent.windows(32)).find_map(|some| {
            let mut worked_out = [0u8; 32];
            let shared = p256::ecdh::SharedSecret::from(p256::FieldBytes::try_from(some).ok()?);
            shared.extract::<Sha256>(Some(SALT)).expand(&info, &mut worked_out).ok()?;
            [some.try_into().ok()?, worked_out]
                .iter()
                .find_map(|key| opened(key, &sent).or_else(|| opened(key, sent.get(POINT..)?)))
        })
    }

    #[test]
    fn what_a_phones_history_keeps_does_not_open_what_stays_good() {
        for what in ["streaming", "server"] {
            let tv = Seal::lasting(what).unwrap();
            let page = tv.address("192.168.1.20:41234/00ff", what, "en");
            let onward = as_the_page_would(&page, "a password that is used for years").unwrap();
            assert!(tv.open(onward.split_once("?d=").unwrap().1).is_some());
            assert_eq!(opened_out_of_the_history(&page, &onward, what), None);
        }
        // The same reader does open a store's one-time code: it is no longer good by then.
        let page = Seal::new().unwrap().address("192.168.1.20:41234/00ff", "gog", "en");
        let onward = as_the_page_would(&page, "one-time-code_123").unwrap();
        assert_eq!(opened_out_of_the_history(&page, &onward, "gog").as_deref(), Some("one-time-code_123"));
    }

    #[test]
    fn what_is_no_public_key_is_refused_and_breaks_nothing() {
        let tv = Seal::lasting("server").unwrap();
        let sent = decode(&tv.sealed("words").unwrap()).unwrap();
        assert_eq!(tv.open(&encode(&sent)).as_deref(), Some("words"));
        let with = |at: usize, to: u8| {
            let mut other = sent.clone();
            other[at] = to;
            other
        };
        let not = [
            // Off the curve, by one letter in either half; then a form nobody sends.
            with(64, sent[64] ^ 1),
            with(1, sent[1] ^ 1),
            with(0, 0),
            with(0, 2),
            with(0, 5),
            // Numbers too large for the curve, no point at all, and cut short anywhere.
            [vec![4], vec![0xff; 64], sent[POINT..].to_vec()].concat(),
            [vec![0; POINT], sent[POINT..].to_vec()].concat(),
            [vec![4], vec![0; 64], sent[POINT..].to_vec()].concat(),
            sent[..POINT].to_vec(),
            sent[..POINT + 12].to_vec(),
            sent[..POINT + 27].to_vec(),
            sent[..40].to_vec(),
            sent[POINT..].to_vec(),
            Vec::new(),
        ];
        for bytes in not {
            assert_eq!(tv.open(&encode(&bytes)), None, "{bytes:?}");
        }
        // And on the page's side: a code that was damaged.
        let good = tv.address("x", "server", "en");
        let With::Pair { secret, .. } = &tv.with else { panic!("not a pair of keys") };
        let shown = point(secret);
        let mut off = shown.clone();
        off[64] ^= 1;
        for bad in [&off[..], &shown[..64], &shown[..0], &[4; 65]] {
            let address = good.replace(&encode(&shown), &encode(bad));
            assert_eq!(as_the_page_would(&address, "words"), None, "{address}");
        }
    }

    #[test]
    fn the_exchange_can_be_tried_without_a_browser() {
        let seal = Seal::new().unwrap();
        let address = seal.address("192.168.1.20:41234/00ff", "gog", "en");
        let onward = as_the_page_would(&address, "one-time-code_123").unwrap();
        let sent = onward.strip_prefix("http://192.168.1.20:41234/00ff?d=").unwrap();
        assert_eq!(seal.open(sent).as_deref(), Some("one-time-code_123"));
        assert_eq!(as_the_page_would("https://example.org/#to=x&k=y", "words"), None);
        assert_eq!(as_the_page_would(&format!("{PAGE}#to=x&k=short"), "words"), None);
    }

    #[test]
    fn the_address_carries_the_key_after_the_hash_and_nowhere_else() {
        let seal = Seal::new().unwrap();
        let address = seal.address("192.168.1.20:41234/00ff", "gog", "de");
        let (page, kept) = address.split_once('#').unwrap();
        assert_eq!(page, PAGE);
        assert!(!page.contains('?'), "nothing is sent to the page's server");
        let key = seal.key().unwrap();
        assert_eq!(kept, format!("to=192.168.1.20:41234/00ff&k={}&s=gog&l=de", encode(key)));
        assert_eq!(decode(&encode(key)).unwrap(), key);
        let address = Seal::lasting("server").unwrap().address("192.168.1.20:41234/00ff", "server", "de");
        let kept = address.strip_prefix(PAGE).unwrap().strip_prefix("#to=192.168.1.20:41234/00ff&p=").unwrap();
        assert_eq!(decode(kept.strip_suffix("&s=server&l=de").unwrap()).unwrap().len(), POINT);
    }

    #[test]
    fn bytes_go_into_letters_and_back() {
        for bytes in [&b""[..], b"a", b"ab", b"abc", b"abcd", &[0, 255, 254, 3, 2, 1, 128]] {
            assert_eq!(decode(&encode(bytes)).as_deref(), Some(bytes));
        }
        // As a browser writes them (checked against one): "hello" is "aGVsbG8".
        assert_eq!(encode(b"hello"), "aGVsbG8");
        assert_eq!(decode("aGVsbG8").as_deref(), Some(&b"hello"[..]));
        for bad in ["aGVsbG8=", "a", "aGVsbG9", "aGVs bG8"] {
            assert_eq!(decode(bad), None, "{bad}");
        }
    }
}
