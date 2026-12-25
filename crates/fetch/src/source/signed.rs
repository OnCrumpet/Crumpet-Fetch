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
use std::sync::{Arc, Mutex};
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
/// How long a store that failed is left alone, where there is a kept copy to go on with.
const AGAIN_AFTER: Duration = Duration::from_secs(60);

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
    /// key they agree to then.
    pub fn forget(&self, url: &str, key: &str) {
        let id = id(url, key);
        let turn = turn(&self.lists.join(&id));
        let mut failed = turn.lock().unwrap_or_else(|e| e.into_inner());
        *failed = None;
        let _ = std::fs::remove_dir_all(self.lists.join(&id));
        let _ = std::fs::remove_file(self.learned.join(format!("{id}.json"))); // (not shown)
    }
}

/// When a store last failed, and why.
type Failed = Option<(Instant, String)>;

/// One reader of a store at a time: two would each fetch the same lists and write them
/// over each other. By its folder.
static TURNS: Mutex<Option<HashMap<PathBuf, Arc<Mutex<Failed>>>>> = Mutex::new(None);

fn turn(folder: &Path) -> Arc<Mutex<Failed>> {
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
    let held = Store { name, url, key, places: None }.read(http)?;
    Ok((held.manifest, held.lists.into_iter().map(|list| (list.address, list.text)).collect()))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs()
}

fn digest(bytes: &[u8]) -> String {
    use sha2::Digest;
    crate::http::hex(&sha2::Sha256::digest(bytes))
}

/// Written whole or not at all.
fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    let new = path.with_extension("new");
    std::fs::write(&new, bytes)?;
    Ok(std::fs::rename(&new, path)?)
}

/// A small file of ours, or nothing where it is not there or cannot be read.
fn kept_json<T: Default + serde::de::DeserializeOwned>(file: Option<PathBuf>) -> T {
    let bytes = file.and_then(|file| std::fs::read(file).ok());
    bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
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

    /// Whether the kept copy was asked for within the hour.
    fn recent(&self, learned: &Learned) -> bool {
        let Asked { asked } = kept_json(self.asked_file());
        now().saturating_sub(asked) < ASK_EVERY && learned.serial > 0
    }

    /// The store and its lists of apps: as kept where they were asked for within the
    /// hour, else asked for now, and as kept again where that fails.
    pub fn read(&self, http: &dyn Http) -> Result<Held> {
        let turn = self.folder().map(|folder| turn(&folder)).unwrap_or_default();
        let mut failed = turn.lock().unwrap_or_else(|e| e.into_inner());
        let learned: Learned = kept_json(self.learned_file());
        if let Some(kept) = self.recent(&learned).then(|| self.kept()).flatten() {
            return Ok(kept);
        }
        // (A store that is down would otherwise be waited for by every search.)
        if let Some((_, why)) = failed.as_ref().filter(|(at, _)| at.elapsed() < AGAIN_AFTER) {
            if let Some(kept) = self.kept() {
                return Ok(Held { old: Some(why.clone()), ..kept });
            }
        }
        match self.fetched(http, &learned) {
            Ok(held) => {
                *failed = None;
                Ok(held)
            }
            Err(e) => {
                let why = e.to_string();
                *failed = Some((Instant::now(), why.clone()));
                self.kept().map(|kept| Held { old: Some(why), ..kept }).ok_or(e)
            }
        }
    }

    /// What the store answers itself, by its signed file.
    pub fn live(&self, http: &dyn Http) -> Result<super::live::Live> {
        let recent = self.recent(&kept_json(self.learned_file()));
        let manifest = match recent.then(|| self.kept_manifest()).flatten() {
            Some(manifest) => manifest,
            None => self.read(http)?.manifest,
        };
        Ok(manifest.live.unwrap_or_default().beside(self.url))
    }

    fn part_file(folder: &Path, part: &Part) -> PathBuf {
        folder.join(format!("{}.json", part.sha256)) // (not shown)
    }

    /// The parts of a manifest that can be used, each with its whole address. A list
    /// named twice is one list.
    fn parts(&self, manifest: &Manifest) -> Vec<(String, Part)> {
        let hex = |sum: &str| sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit());
        let mut seen = std::collections::HashSet::new();
        manifest
            .apps
            .iter()
            .filter_map(|part| {
                let part = Part { url: part.url.clone(), sha256: part.sha256.to_lowercase() };
                hex(&part.sha256).then_some(())?;
                Some((super::own::whole(self.url, &part.url)?, part))
            })
            .filter(|(_, part)| seen.insert(part.sha256.clone()))
            .take(LISTS_AT_MOST)
            .collect()
    }

    fn kept_manifest(&self) -> Option<Manifest> {
        read_manifest(&std::fs::read(self.folder()?.join("manifest.json")).ok()?).ok()
    }

    /// The copy on this device, whole and as its file names it, or none.
    fn kept(&self) -> Option<Held> {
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

    fn fetched(&self, http: &dyn Http, learned: &Learned) -> Result<Held> {
        let (bytes, manifest) = self.genuine(http, learned)?;
        let folder = self.folder();
        if let Some(folder) = &folder {
            std::fs::create_dir_all(folder)?;
        }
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
                    let bytes = fetch(http, &address, room)?;
                    if digest(&bytes) != part.sha256 {
                        return Err(not_genuine(
                            self.name,
                            format!("Its list at {address} isn't the one its signed file names."),
                        ));
                    }
                    if let Some(file) = &file {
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
        if let (Some(folder), Some(learned_file), Some(asked_file)) = (&folder, self.learned_file(), self.asked_file())
        {
            // A key it names now counts from now on, beside those it named before.
            let mut keys = learned.keys.clone();
            for key in &manifest.keys {
                if key != self.key && !keys.contains(key) && fingerprint(key).is_some() && keys.len() < 16 {
                    keys.push(key.clone());
                }
            }
            // (Before the copy itself: one that is in place with its serial forgotten
            // could be followed by an older one.)
            std::fs::create_dir_all(learned_file.parent().unwrap_or(Path::new("")))?;
            put(&learned_file, &serde_json::to_vec(&Learned { serial: manifest.serial, keys })?)?;
            put(&folder.join("manifest.json"), &bytes)?;
            put(&asked_file, &serde_json::to_vec(&Asked { asked: now() })?)?;
            self.sweep(folder, &manifest);
        }
        Ok(Held { manifest, lists, old: None })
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
