//! Crumpet stores: a list of apps (`source::own`) whose owner signs it.
//!
//! A plain list is as trustworthy as the server it lies on. A signed one says who
//! made it: the first time, the person agrees to its key, and from then on nothing is
//! read from the store that this key did not sign, whoever has got into its server.
//! No server of Crumpet's has a part in it, and nobody has to be asked.
//!
//! Two files, wherever the store's owner puts them (`docs/STORES.md` has the format):
//!
//! * `crumpet-store.json`: who the store is, its key, and the lists of its apps, each
//!   with its sha256.
//! * `crumpet-store.json.sig` beside it: signatures (Ed25519) over that file, byte for
//!   byte.
//!
//! What is checked, in this order, before a word of it is used:
//!
//! 1. A key the person agreed to signed the file. A store that changes its key signs
//!    with both for a while: a file signed with the old key may name new ones, which
//!    count from then on.
//! 2. It is not older than the one read last (`serial`), so that nobody can hand out
//!    an old list with an old, unsafe version in it.
//! 3. Each list of apps is the one the file names, by its sha256.
//! 4. Each file of an app has a sha256, which the download is held to when it is
//!    installed. One without is left out.
//!
//! What it lists is kept in `<cache>/stores/<id>/`, so that a store that cannot be
//! reached is read as it last was. What was learned of it, its serial and any newer key,
//! is kept beside the settings (`<config>/stores/<id>.json`), where emptying the cache
//! does not reach it. The id is made of the store's address and the key the person agreed
//! to ([`id`]): another store never finds what was kept of this one, whatever it is called.

use crate::error::{Error, Result};
use crate::http::Http;
use crate::told::{Action, Told};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// What the file is called, and where a store may put it so that its name alone
/// (`apps.example.org`) is enough to find it.
pub const FILE: &str = "crumpet-store.json"; // (not shown)
pub const WELL_KNOWN: &str = "/.well-known/crumpet-store.json"; // (not shown)
/// The version of the format this reads.
pub const FORMAT: u32 = 1;

const MANIFEST_AT_MOST: u64 = 1 << 20;
/// Of all a store's lists together.
const LISTS_WEIGH_AT_MOST: u64 = if cfg!(test) { 100 << 10 } else { 64 << 20 };
const LISTS_AT_MOST: usize = 64;
const ASK_EVERY: u64 = 60 * 60;
/// How long a store that failed is left alone: with a kept copy to go on with, and
/// without one, where somebody is more likely to be waiting for it.
const AGAIN_AFTER: Duration = Duration::from_secs(60);
const AGAIN_AFTER_NOTHING: Duration = Duration::from_secs(5);
/// How long fetching all of a store may take, and how long another reader waits for that
/// before it goes on with the kept copy.
const READ_WITHIN: Duration = Duration::from_secs(10 * 60);
const WAIT_AT_MOST: Duration = if cfg!(test) { Duration::from_millis(300) } else { Duration::from_secs(45) };

/// `crumpet-store.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub format: u32,
    pub name: String,
    pub summary: String,
    pub homepage: String,
    pub operator: Operator,
    pub policies: Policies,
    /// Its public keys, each as 44 letters of Base64.
    pub keys: Vec<String>,
    /// Higher every time the file is published.
    pub serial: u64,
    /// The lists of apps, in the format of `docs/OWN-SOURCES.md`.
    pub apps: Vec<Part>,
    /// What it answers itself, beside its lists (see `source::live`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live: Option<super::live::Live>,
}

/// Who runs it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Operator {
    pub name: String,
    pub contact: String,
}

/// Pages where the store says how it does things.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policies {
    pub privacy: String,
    pub terms: String,
    pub review: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    pub url: String,
    pub sha256: String,
}

impl Manifest {
    /// Its lists that can be used, each with its whole address, and what is wrong with
    /// the others. `shared`: as [`Store::shared`].
    fn sorted(&self, base: &str, shared: bool) -> (Vec<(String, Part)>, Vec<String>) {
        let (mut parts, mut wrong) = (Vec::new(), Vec::new());
        let mut seen = std::collections::HashSet::new();
        for part in &self.apps {
            let sha256 = part.sha256.to_lowercase();
            let hex = sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit());
            let why = match super::own::whole(base, &part.url) {
                None => "it has no address that can be used", // (not shown)
                Some(address) if shared && !crate::recipe::on_a_website(&address) => "it is not on a website", // (not shown)
                Some(_) if !hex => "its sha256 is not 64 hexadecimal digits", // (not shown)
                Some(_) if seen.contains(&sha256) => "the same list is named twice", // (not shown)
                Some(_) if parts.len() == LISTS_AT_MOST => "a store can have 64 lists at most", // (not shown)
                Some(address) => {
                    seen.insert(sha256.clone());
                    parts.push((address, Part { url: part.url.clone(), sha256 }));
                    continue;
                }
            };
            wrong.push(format!("the list {} is left out: {why}", part.url)); // (not shown)
        }
        (parts, wrong)
    }

    /// What is wrong with it, for whoever runs the store at `base`: its lists that are
    /// left out, and what of `live` is.
    pub fn problems(&self, base: &str) -> Vec<String> {
        let live = self.live.iter().flat_map(|live| live.problems(base));
        self.sorted(base, false).1.into_iter().chain(live).collect()
    }
}

/// What was learned of a store, and must not be forgotten with the cache.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Learned {
    serial: u64,
    /// Keys the store itself has named since the person agreed to the first.
    keys: Vec<String>,
}

/// When the kept copy was asked for.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Asked {
    asked: u64,
}

/// One list of apps, and the address the names in it are beside.
pub(super) struct List {
    pub address: String,
    pub text: String,
}

/// The fingerprint of a key, as it is shown: the SHA-256 of its 32 bytes.
pub fn fingerprint(key: &str) -> Option<String> {
    use sha2::Digest;
    let bytes = crate::b64::decode(key).filter(|bytes| bytes.len() == 32)?;
    Some(crate::http::hex(&sha2::Sha256::digest(bytes)))
}

/// Is `signature` over `message` by `key` (both as Base64)?
#[cfg(feature = "net")]
fn signed_by(key: &str, message: &[u8], signature: &str) -> bool {
    use aws_lc_rs::signature::{UnparsedPublicKey, ED25519};
    let (Some(key), Some(signature)) = (crate::b64::decode(key), crate::b64::decode(signature)) else { return false };
    key.len() == 32 && UnparsedPublicKey::new(&ED25519, key).verify(message, &signature).is_ok()
}

/// (Without the network no store is read, and there is nothing to check with.)
#[cfg(not(feature = "net"))]
fn signed_by(_: &str, _: &[u8], _: &str) -> bool {
    false
}

/// Which of `keys` signed this, by the text of its `.sig` file: a line for each
/// signature, the key and then the signature.
fn who_signed<'a>(keys: &'a [String], message: &[u8], signatures: &str) -> Option<&'a String> {
    let lines = || signatures.lines().take(16).filter_map(|line| line.trim().split_once(' '));
    keys.iter().find(|key| lines().any(|(by, sig)| by == key.as_str() && signed_by(key, message, sig.trim())))
}

fn fetch(http: &dyn Http, url: &str, at_most: u64) -> Result<Vec<u8>> {
    // Past the cache of answers: the two files belong together, and an hour-old one
    // of either would fail the check.
    match http.get_if_changed(url, None, None, at_most) {
        Ok(Some(answer)) => Ok(answer.bytes),
        Ok(None) => Err(Error::Network(format!("Nothing came from {url}."))),
        // (What stands in for the network in a demonstration has only this.)
        Err(Error::Unsupported(_)) => Ok(http.get(url)?.into_bytes()),
        Err(e) => Err(e),
    }
}

fn not_genuine(name: &str, detail: impl Into<String>) -> Error {
    Told::new(format!("{name} failed its signature check."))
        .detail(format!("{} Nothing from it was read.", detail.into()))
        .action(Action::TryAgain)
        .into()
}

/// Is this the text of a `crumpet-store.json`, and not of a plain list of apps? (Both
/// have `apps`: here each is a place, there an app.)
pub fn is_manifest(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text).is_ok_and(|file| file["keys"].is_array() && file["serial"].is_u64())
}

fn read_manifest(bytes: &[u8]) -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_slice(bytes)
        .map_err(|e| Told::new("This store's file can't be read.").detail(format!("In its {FILE}: {e}.")))?;
    if manifest.format > FORMAT {
        return Err(Told::new("This store needs a newer Crumpet Market.")
            .detail(format!(
                "Its file is written in format {}, and this version reads up to {FORMAT}.",
                manifest.format
            ))
            .into());
    }
    Ok(manifest)
}

/// A store looked at, before the person has agreed to its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    pub manifest: Manifest,
    /// The key that signed it.
    pub key: String,
    pub fingerprint: String,
}

/// Fetch and check a store for the first time: by its own key, since there is no other
/// word to go by, or by the one whose fingerprint the link gave.
pub fn look(http: &dyn Http, url: &str, wanted: Option<&str>) -> Result<Looked> {
    let bytes = fetch(http, url, MANIFEST_AT_MOST)?;
    let manifest = read_manifest(&bytes)?;
    let signatures = fetch(http, &format!("{url}.sig"), 64 << 10).map_err(|e| {
        Told::new("This store isn't signed.")
            .detail(format!("Its {FILE}.sig could not be fetched: {e}"))
            .action(Action::TryAgain)
    })?;
    let mut keys = manifest.keys.clone();
    if let Some(wanted) = wanted {
        keys.retain(|key| fingerprint(key).as_deref() == Some(wanted));
        if keys.is_empty() {
            return Err(Told::new("This store's key doesn't match the link.")
                .detail(format!(
                    "The link names the key {wanted}, and the store shows another. Either it changed its key, or something answered in its place."
                ))
                .into());
        }
    }
    let name = Some(manifest.name.trim()).filter(|name| !name.is_empty()).unwrap_or("This store").to_string();
    let key = who_signed(&keys, &bytes, &String::from_utf8_lossy(&signatures))
        .ok_or_else(|| not_genuine(&name, format!("None of its own keys signed its {FILE}.")))?
        .clone();
    let fingerprint = fingerprint(&key).unwrap_or_default();
    Ok(Looked { manifest, key, fingerprint })
}

/// What a store is known by on this device, for all that is kept of it and of the
/// person's sign-in there: made of its address and the key they agreed to, so that no
/// other store has the same.
pub fn id(url: &str, key: &str) -> String {
    digest(format!("{url}\n{key}").as_bytes())[..32].to_string()
}

/// The folders what is kept of signed stores goes in.
#[derive(Debug, Clone)]
pub struct Places {
    /// `<cache>/stores`: their lists.
    pub lists: PathBuf,
    /// `<config>/stores`: what was learned of them.
    pub learned: PathBuf,
}

impl Places {
    /// Forget a store, when the person takes it out. Added again, it starts from the
    /// key they agree to then. Whoever is reading it just now is not waited for, and
    /// keeps nothing of what they get.
    pub fn forget(&self, url: &str, key: &str) -> Result<()> {
        let id = id(url, key);
        let turn = turn(&self.lists.join(&id));
        let mut state = turn.state();
        *state = State { forgotten: state.forgotten + 1, failed: None };
        let _alone = self.learned.is_dir().then(|| self.alone());
        let gone = |done: std::io::Result<()>| match done {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
        let lists = gone(std::fs::remove_dir_all(self.lists.join(&id)));
        // (With what a write that was cut short left of it.)
        let learned = std::fs::read_dir(&self.learned).into_iter().flatten().flatten();
        let mut files = learned.filter(|file| file.file_name().to_string_lossy().starts_with(&id));
        files.try_for_each(|file| gone(std::fs::remove_file(file.path())))?;
        Ok(lists?)
    }

    /// How often this store has been taken out so far. Whoever reads it says so with each
    /// read, and what is read for a source from before the last time is not kept.
    pub(super) fn since(&self, url: &str, key: &str) -> u64 {
        turn(&self.lists.join(id(url, key))).state().forgotten
    }

    /// Does another Crumpet app on this device have the store too, by its settings
    /// (`<config>/<app>/settings.json`)? What is kept of it is for both. Whoever asks
    /// has taken it out of their own already.
    pub(crate) fn still_wanted(&self, url: &str, key: &str) -> bool {
        fn has(value: &serde_json::Value, url: &str, key: &str) -> bool {
            let is = |fields: &serde_json::Map<String, serde_json::Value>, what: &str| {
                fields.values().any(|value| value.as_str() == Some(what))
            };
            match value {
                serde_json::Value::Object(fields) => {
                    (is(fields, url) && is(fields, key)) || fields.values().any(|value| has(value, url, key))
                }
                serde_json::Value::Array(all) => all.iter().any(|value| has(value, url, key)),
                _ => false,
            }
        }
        let apps = self.learned.parent().and_then(|config| std::fs::read_dir(config).ok()).into_iter().flatten();
        let settings = apps.flatten().filter_map(|app| std::fs::read(app.path().join("settings.json")).ok());
        let mut settings = settings.filter_map(|text| serde_json::from_slice::<serde_json::Value>(&text).ok());
        settings.any(|settings| has(&settings, url, key))
    }

    /// Held while what was learned is read and written again: every Crumpet app on the
    /// device shares it, and the slower of two would put an older serial back. (Where the
    /// disk knows no locks, it is done all the same.)
    fn alone(&self) -> Option<std::fs::File> {
        let file = std::fs::File::create(self.learned.join("lock")).ok()?;
        file.lock().ok()?;
        Some(file)
    }
}

/// One store's readers in this program.
#[derive(Default)]
struct Turn {
    /// One at a time: two would each fetch the same lists. Held while it is fetched.
    reader: Mutex<()>,
    /// Held for a moment only, and while files are written.
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// How often it was taken out: a reader that began before keeps nothing.
    forgotten: u64,
    /// When it last failed, and why: in a line, and in full.
    failed: Option<(Instant, String, Told)>,
}

impl Turn {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Be the one that reads, unless another takes too long over it.
    fn reader(&self) -> Option<MutexGuard<'_, ()>> {
        let until = Instant::now() + WAIT_AT_MOST;
        loop {
            match self.reader.try_lock() {
                Ok(turn) => return Some(turn),
                Err(TryLockError::Poisoned(turn)) => return Some(turn.into_inner()),
                Err(TryLockError::WouldBlock) if Instant::now() >= until => return None,
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }
}

/// By the store's folder.
static TURNS: Mutex<Option<HashMap<PathBuf, Arc<Turn>>>> = Mutex::new(None);

fn turn(folder: &Path) -> Arc<Turn> {
    let mut turns = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    turns.get_or_insert_with(HashMap::new).entry(folder.to_path_buf()).or_default().clone()
}

/// A store the person has agreed to, as kept on this device.
pub(super) struct Store<'a> {
    pub name: &'a str,
    pub url: &'a str,
    /// The key the person agreed to.
    pub key: &'a str,
    /// `None` keeps nothing (a demonstration).
    pub places: Option<&'a Places>,
    /// How often it had been taken out when whoever reads it began ([`Places::since`]).
    pub since: u64,
    /// Somebody shared it as a plugin: its lists are fetched only from websites.
    pub shared: bool,
}

/// A store as it was read.
pub(super) struct Held {
    pub manifest: Manifest,
    pub lists: Vec<List>,
    /// Why this is an old copy, where it could not be read anew.
    pub old: Option<String>,
}

/// A store as it is there now, for whoever runs it, to check it: its file, and its lists,
/// each with its address. Nothing is kept.
pub fn as_published(http: &dyn Http, name: &str, url: &str, key: &str) -> Result<(Manifest, Vec<(String, String)>)> {
    let held = Store { name, url, key, places: None, since: 0, shared: false }.read(http)?;
    Ok((held.manifest, held.lists.into_iter().map(|list| (list.address, list.text)).collect()))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs()
}

fn digest(bytes: &[u8]) -> String {
    use sha2::Digest;
    crate::http::hex(&sha2::Sha256::digest(bytes))
}

/// Written whole or not at all. (Named for this process: another may write it too.)
fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    let new = path.with_extension(format!("{}.new", std::process::id())); // (not shown)
    std::fs::write(&new, bytes)?;
    Ok(std::fs::rename(&new, path)?)
}

impl Learned {
    /// With a serial and keys that are known from elsewhere, too.
    fn and(mut self, serial: u64, keys: &[String], agreed: &str) -> Learned {
        self.serial = self.serial.max(serial);
        for key in keys {
            if key != agreed && !self.keys.contains(key) && fingerprint(key).is_some() && self.keys.len() < 16 {
                self.keys.push(key.clone());
            }
        }
        self
    }
}

impl Store<'_> {
    fn folder(&self) -> Option<PathBuf> {
        Some(self.places?.lists.join(id(self.url, self.key)))
    }

    fn learned_file(&self) -> Option<PathBuf> {
        Some(self.places?.learned.join(format!("{}.json", id(self.url, self.key))))
        // (not shown)
    }

    fn asked_file(&self) -> Option<PathBuf> {
        Some(self.folder()?.join("asked.json"))
    }

    /// What was learned of it so far. A file that is there and cannot be read (cut short
    /// by a power cut) is not one that never was: that would let an older list in, and
    /// forget the key the store changed to. The kept copy knows the most of both, and
    /// where there is none, nothing is read until the person adds the store anew.
    fn learned(&self) -> Result<Learned> {
        let Some(file) = self.learned_file() else { return Ok(Learned::default()) };
        let read = match std::fs::read(file) {
            Ok(bytes) => serde_json::from_slice(&bytes).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Learned::default()),
            Err(_) => None,
        };
        match (read, self.kept_manifest()) {
            (read, Some(kept)) => Ok(read.unwrap_or_default().and(kept.serial, &kept.keys, self.key)),
            (Some(read), None) => Ok(read),
            (None, None) => Err(Told::new(format!("What is known of {} can't be read.", self.name))
                .detail(
                    "The file with its newest key is damaged, so its list can't be checked. Remove the store and \
                     add it again.",
                )
                .into()),
        }
    }

    /// Whether the kept copy was asked for within the hour. (Not at a time that is still
    /// to come: the clock was wrong then, or is now.)
    fn recent(&self, learned: &Learned) -> bool {
        let asked = self.asked_file().and_then(|file| std::fs::read(file).ok());
        let asked: Asked = asked.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        now().checked_sub(asked.asked).is_some_and(|age| age < ASK_EVERY) && learned.serial > 0
    }

    /// The store and its lists of apps: as kept where they were asked for within the
    /// hour, else asked for now, and as kept again where that fails.
    pub fn read(&self, http: &dyn Http) -> Result<Held> {
        let turn = self.folder().map(|folder| turn(&folder)).unwrap_or_default();
        let Some(_reader) = turn.reader() else {
            let slow = format!("{} takes too long to answer. Try again later.", self.name);
            let kept = self.kept().map(|kept| Held { old: Some(slow.clone()), ..kept });
            return kept.ok_or(Error::Network(slow));
        };
        let learned = self.learned()?;
        if let Some(kept) = self.recent(&learned).then(|| self.kept()).flatten() {
            return Ok(kept);
        }
        // (A store that is down would otherwise be waited for by every search.)
        let failed = turn.state().failed.clone();
        if let Some((at, why, told)) = failed {
            match self.kept() {
                Some(kept) if at.elapsed() < AGAIN_AFTER => return Ok(Held { old: Some(why), ..kept }),
                None if at.elapsed() < AGAIN_AFTER_NOTHING => return Err(told.into()),
                _ => {}
            }
        }
        let read = self.fetched(http, &learned, &turn);
        let mut state = turn.state();
        if state.forgotten == self.since {
            // (Plain http is a question to the person, not a failure.)
            let failed = read.as_ref().err().filter(|e| !matches!(e, Error::PlainHttp { .. }));
            state.failed = failed.map(|e| (Instant::now(), e.to_string(), e.told(self.name)));
        }
        drop(state);
        read.or_else(|e| self.kept().map(|kept| Held { old: Some(e.to_string()), ..kept }).ok_or(e))
    }

    /// What the store answers itself, by its signed file.
    pub fn live(&self, http: &dyn Http) -> Result<super::live::Live> {
        let recent = self.learned().is_ok_and(|learned| self.recent(&learned));
        let manifest = match recent.then(|| self.kept_manifest()).flatten() {
            Some(manifest) => manifest,
            None => self.read(http)?.manifest,
        };
        Ok(manifest.live.unwrap_or_default().beside(self.url))
    }

    /// The same as it is kept, without asking the store.
    pub fn kept_live(&self) -> super::live::Live {
        self.kept_manifest().and_then(|manifest| manifest.live).unwrap_or_default().beside(self.url)
    }

    fn part_file(folder: &Path, part: &Part) -> PathBuf {
        folder.join(format!("{}.json", part.sha256)) // (not shown)
    }

    /// The parts of a manifest that can be used, each with its whole address. A list
    /// named twice is one list.
    fn parts(&self, manifest: &Manifest) -> Vec<(String, Part)> {
        manifest.sorted(self.url, self.shared).0
    }

    fn kept_manifest(&self) -> Option<Manifest> {
        read_manifest(&std::fs::read(self.folder()?.join("manifest.json")).ok()?).ok()
    }

    /// The copy on this device, whole and as its file names it, or none.
    pub fn kept(&self) -> Option<Held> {
        let folder = self.folder()?;
        let manifest = self.kept_manifest()?;
        let lists = self.parts(&manifest).into_iter().map(|(address, part)| {
            let bytes = std::fs::read(Store::part_file(&folder, &part)).ok()?;
            let text = (digest(&bytes) == part.sha256).then(|| String::from_utf8(bytes).ok()).flatten()?;
            Some(List { address, text })
        });
        Some(Held { lists: lists.collect::<Option<_>>()?, manifest, old: None })
    }

    /// The store's file as it is there now, once it has passed every check.
    fn genuine(&self, http: &dyn Http, learned: &Learned) -> Result<(Vec<u8>, Manifest)> {
        let bytes = fetch(http, self.url, MANIFEST_AT_MOST)?;
        let signatures = fetch(http, &format!("{}.sig", self.url), 64 << 10)?;
        let mut keys = vec![self.key.to_string()];
        keys.extend(learned.keys.iter().cloned());
        if who_signed(&keys, &bytes, &String::from_utf8_lossy(&signatures)).is_none() {
            return Err(not_genuine(
                self.name,
                format!("Its {FILE} isn't signed with the key you agreed to when you added it."),
            ));
        }
        let manifest = read_manifest(&bytes)?;
        if manifest.serial < learned.serial {
            return Err(not_genuine(
                self.name,
                format!(
                    "It sent an older list ({}) than the one it sent before ({}).",
                    manifest.serial, learned.serial
                ),
            ));
        }
        Ok((bytes, manifest))
    }

    fn fetched(&self, http: &dyn Http, learned: &Learned, turn: &Turn) -> Result<Held> {
        let until = Instant::now() + READ_WITHIN;
        let (bytes, manifest) = self.genuine(http, learned)?;
        let folder = self.folder();
        let mut lists = Vec::new();
        let mut room = LISTS_WEIGH_AT_MOST;
        for (address, part) in self.parts(&manifest) {
            let file = folder.as_ref().map(|folder| Store::part_file(folder, &part));
            // One that has not changed is not fetched again.
            let kept =
                file.as_ref().and_then(|file| std::fs::read(file).ok()).filter(|kept| digest(kept) == part.sha256);
            let bytes = match kept {
                Some(kept) => kept,
                None => {
                    if Instant::now() > until {
                        return Err(Error::Network(format!(
                            "{} takes too long to answer. Try again later.",
                            self.name
                        )));
                    }
                    let bytes = fetch(http, &address, room)?;
                    if digest(&bytes) != part.sha256 {
                        return Err(not_genuine(
                            self.name,
                            format!("Its list at {address} isn't the one its signed file names."),
                        ));
                    }
                    let state = turn.state();
                    if let (Some(file), Some(folder)) =
                        (&file, folder.as_ref().filter(|_| state.forgotten == self.since))
                    {
                        std::fs::create_dir_all(folder)?;
                        put(file, &bytes)?;
                    }
                    bytes
                }
            };
            room = room.checked_sub(bytes.len() as u64).ok_or_else(|| {
                Told::new(format!("{}'s lists are too large to read.", self.name))
                    .detail("Together they are more than 64 MB.")
            })?;
            let text = String::from_utf8(bytes).map_err(|_| Error::Parse(format!("{address} is not text.")))?;
            lists.push(List { address, text });
        }
        let state = turn.state();
        if state.forgotten == self.since && !self.keep(&bytes, &manifest)? {
            // Another Crumpet app was quicker, and got a newer one.
            return self.kept().ok_or_else(|| not_genuine(self.name, "It sent an older list than the one before."));
        }
        Ok(Held { manifest, lists, old: None })
    }

    /// Keep the store's file, whose lists are in place, and what it teaches. False where
    /// a newer one was kept meanwhile, which stays.
    fn keep(&self, bytes: &[u8], manifest: &Manifest) -> Result<bool> {
        let (Some(places), Some(folder), Some(learned_file), Some(asked_file)) =
            (self.places, self.folder(), self.learned_file(), self.asked_file())
        else {
            return Ok(true);
        };
        std::fs::create_dir_all(&places.learned)?;
        std::fs::create_dir_all(&folder)?;
        let _alone = places.alone();
        // (Read again: it may be another's by now.)
        let learned = self.learned()?;
        if learned.serial > manifest.serial {
            return Ok(false);
        }
        // A key it names now counts from now on, beside those it named before.
        let learned = learned.and(manifest.serial, &manifest.keys, self.key);
        // (Before the copy itself: one that is in place with its serial forgotten
        // could be followed by an older one.)
        crate::library::write_private(&learned_file, &serde_json::to_vec(&learned)?)?;
        put(&folder.join("manifest.json"), bytes)?;
        put(&asked_file, &serde_json::to_vec(&Asked { asked: now() })?)?;
        self.sweep(&folder, manifest);
        Ok(true)
    }

    /// Lists it no longer names are not kept.
    fn sweep(&self, folder: &Path, manifest: &Manifest) {
        let named: Vec<PathBuf> = self.parts(manifest).iter().map(|(_, part)| Store::part_file(folder, part)).collect();
        let Ok(files) = std::fs::read_dir(folder) else { return };
        for file in files.flatten().map(|file| file.path()) {
            let is_list = file.file_stem().is_some_and(|stem| stem.len() == 64);
            if is_list && !named.contains(&file) {
                let _ = std::fs::remove_file(file);
            }
        }
    }
}

/// For whoever runs a store: a new key, as the secret to keep (PKCS#8, Base64) and the
/// public key for `keys`.
#[cfg(feature = "net")]
pub fn new_key() -> Result<(String, String)> {
    use aws_lc_rs::signature::Ed25519KeyPair;
    let secret = Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new())
        .map_err(|_| Error::Unsupported("No key could be made.".into()))?; // (not shown)
    let secret = crate::b64::encode(secret.as_ref());
    let public = public_key(&secret)?;
    Ok((secret, public))
}

#[cfg(feature = "net")]
fn pair(secret: &str) -> Result<aws_lc_rs::signature::Ed25519KeyPair> {
    let odd = "That is not a store's secret key."; // (not shown)
    crate::b64::decode(secret)
        .and_then(|bytes| aws_lc_rs::signature::Ed25519KeyPair::from_pkcs8(&bytes).ok())
        .ok_or_else(|| Error::Unsupported(odd.into()))
}

/// The public key that goes with a secret one.
#[cfg(feature = "net")]
pub fn public_key(secret: &str) -> Result<String> {
    use aws_lc_rs::signature::KeyPair;
    Ok(crate::b64::encode(pair(secret)?.public_key().as_ref()))
}

/// Get a store's file ready to be published: each of its lists that lies beside it
/// (`read` gives a file's bytes by its name) gets its sha256, the key is named, and
/// the serial goes up. Anything else in the file is left as it is. The file and its
/// `.sig`, both to be written as given. With more than one key (a store changing its
/// key), all of them are named and each signs.
#[cfg(feature = "net")]
pub fn publish(secrets: &[&str], file: &str, read: impl Fn(&str) -> Option<Vec<u8>>) -> Result<(String, String)> {
    let unreadable = |what: String| Error::from(Told::new(format!("{FILE} can't be signed.")).detail(what)); // (not shown)
    let mut written: serde_json::Value = serde_json::from_str(file).map_err(|e| unreadable(e.to_string()))?;
    if !written.is_object() {
        return Err(unreadable("It is not a JSON object.".into())); // (not shown)
    }
    for part in written["apps"].as_array_mut().into_iter().flatten() {
        let url = part["url"].as_str().unwrap_or("").to_string();
        match read(&url) {
            Some(bytes) => part["sha256"] = digest(&bytes).into(),
            None if part["sha256"].is_string() => {}
            None => return Err(unreadable(format!("The list {url} isn't beside it, and has no sha256."))), // (not shown)
        }
    }
    let mut keys = written["keys"].as_array().cloned().unwrap_or_default();
    for secret in secrets {
        let public = public_key(secret)?;
        if !keys.iter().any(|key| key == public.as_str()) {
            keys.push(public.into());
        }
    }
    written["keys"] = keys.into();
    written["format"] = FORMAT.into();
    written["serial"] = (written["serial"].as_u64().unwrap_or(0) + 1).into();
    let text = serde_json::to_string_pretty(&written)? + "\n";
    read_manifest(text.as_bytes())?;
    let signatures = secrets.iter().map(|secret| sign(secret, text.as_bytes())).collect::<Result<String>>()?;
    Ok((text, signatures))
}

/// The line for the `.sig` file: this file, signed with this key.
#[cfg(feature = "net")]
pub fn sign(secret: &str, file: &[u8]) -> Result<String> {
    let signature = crate::b64::encode(pair(secret)?.sign(file).as_ref());
    Ok(format!("{} {signature}\n", public_key(secret)?))
}

#[cfg(all(test, feature = "net"))]
mod tests;
