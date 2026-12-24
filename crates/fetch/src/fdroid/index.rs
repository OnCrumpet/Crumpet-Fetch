//! `entry.json` and `index-v2.json`: what an F-Droid-format repository says it has.
//!
//! * `entry.json` (inside the signed `entry.jar`, see `jar`): when the repository
//!   was last made, where its index is with its sha256 and size, and lists of what
//!   changed since earlier times (`diffs`, named by the time they start from).
//! * `index-v2.json`: `repo` (its name, description, mirrors, and what its
//!   categories and anti-features are called) and `packages.<id>`, each with
//!   `metadata` (name, summary, description and icon by language, categories, links)
//!   and `versions.<sha256 of the file>` (`file` with name, sha256 and size;
//!   `manifest` with versionName, versionCode, `usesSdk`, `maxSdkVersion`,
//!   `nativecode`, `features`, `signer`; `releaseChannels`; `antiFeatures`;
//!   `whatsNew`).
//! * A list of changes has the same shape and is laid over the index as a JSON merge
//!   patch (RFC 7386): what it names replaces what was there, and `null` takes away.
//!
//! F-Droid's own index is some 78 MB, so it is never held whole. It is read as it
//! streams by, one app at a time, and of each app only what Crumpet shows or decides
//! by is kept (see [`slim`]), in two languages at most (see [`prune`]): the person's
//! and English.
//!
//! References:
//! * The format as F-Droid's client reads it:
//!   <https://gitlab.com/fdroid/fdroidclient/-/tree/master/libs/index/src/commonMain/kotlin/org/fdroid/index/v2>
//!   (`IndexV2.kt`, `PackageV2.kt`)
//! * As F-Droid's server writes it: <https://gitlab.com/fdroid/fdroidserver/-/blob/master/fdroidserver/index.py>,
//!   and which `uses-feature` lines become `features` (only required ones):
//!   `scan_apk_androguard` in `fdroidserver/update.py`
//! * <https://f-droid.org/docs/All_our_APIs/>
//! * JSON merge patch: <https://www.rfc-editor.org/rfc/rfc7386>
//!
//! [Checked against the index of guardianproject.info (15 apps) and f-droid.org
//! (5,152 apps) on 2026-12-18.]

use crate::error::{Error, Result};
use serde::de::{DeserializeOwned, DeserializeSeed, MapAccess, Visitor};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// `entry.json`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Entry {
    /// When the repository was last made, in milliseconds since 1970. What tells
    /// one state of it from the next.
    pub timestamp: u64,
    #[serde(default)]
    pub version: u64,
    pub index: EntryFile,
    /// Lists of changes, each named by the `timestamp` it starts from.
    #[serde(default)]
    pub diffs: BTreeMap<String, EntryFile>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct EntryFile {
    /// Its place under the repository's address, with the leading `/`.
    pub name: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default, rename = "numPackages")]
    pub packages: u64,
}

impl Entry {
    pub fn read(json: &[u8]) -> Result<Entry> {
        let entry: Entry = serde_json::from_slice(json)?;
        let sound = |file: &EntryFile| in_repository(&file.name) && is_sha256(&file.sha256);
        if !sound(&entry.index) || !entry.diffs.values().all(sound) {
            return Err(Error::Parse("entry.json names a file outside its repository, or without a checksum".into()));
        }
        Ok(entry)
    }
}

/// A file's place as a repository gives it: under the repository, and nothing that
/// would make the address mean something else.
pub fn in_repository(name: &str) -> bool {
    name.starts_with('/')
        && name.len() < 400
        && !name.contains("..")
        && !name.contains("//")
        && name.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '?' | '#' | '\\' | '%' | '"' | '<' | '>'))
}

pub fn is_sha256(hex: &str) -> bool {
    hex.len() == 64 && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

/// What is kept of an app's `metadata`, of a version, of its `manifest`, and of
/// the `repo` block. Everything else (permissions, graphics, donation ids, other
/// sizes of screenshot) is let go as it streams by.
const METADATA: [&str; 16] = [
    "name",
    "summary",
    "description",
    "icon",
    "categories",
    "added",
    "lastUpdated",
    "license",
    "authorName",
    "webSite",
    "sourceCode",
    "issueTracker",
    "changelog",
    "donate",
    "preferredSigner",
    "screenshots",
];
const VERSION: [&str; 6] = ["added", "file", "manifest", "releaseChannels", "antiFeatures", "whatsNew"];
const MANIFEST: [&str; 7] =
    ["versionName", "versionCode", "usesSdk", "maxSdkVersion", "signer", "nativecode", "features"];
const SCREENSHOTS: [&str; 2] = ["phone", "tv"];
const REPO: [&str; 8] =
    ["name", "description", "icon", "address", "timestamp", "antiFeatures", "categories", "releaseChannels"];

fn keep(value: &mut Value, keys: &[&str]) {
    if let Value::Object(map) = value {
        map.retain(|key, _| keys.contains(&key.as_str()));
    }
}

/// An app as the index (or a list of changes) has it, down to what is kept. Works
/// the same on both: what a list of changes takes away (`null`) stays said.
pub fn slim(app: &mut Value) {
    keep(app, &["metadata", "versions"]);
    // Of a picture only where it is: it is fetched like any picture, and shown.
    let name_only = |by_language: Option<&mut Value>| {
        if let Some(Value::Object(by_language)) = by_language {
            for files in by_language.values_mut() {
                match files {
                    Value::Array(files) => files.iter_mut().for_each(|file| keep(file, &["name"])),
                    file => keep(file, &["name"]),
                }
            }
        }
    };
    if let Some(metadata) = app.get_mut("metadata") {
        keep(metadata, &METADATA);
        name_only(metadata.get_mut("icon"));
        if let Some(screenshots) = metadata.get_mut("screenshots") {
            keep(screenshots, &SCREENSHOTS);
            for key in SCREENSHOTS {
                name_only(screenshots.get_mut(key));
            }
        }
    }
    if let Some(Value::Object(versions)) = app.get_mut("versions") {
        for version in versions.values_mut() {
            keep(version, &VERSION);
            if let Some(file) = version.get_mut("file") {
                keep(file, &["name", "sha256", "size"]);
            }
            if let Some(manifest) = version.get_mut("manifest") {
                keep(manifest, &MANIFEST);
            }
        }
    }
}

/// The same for the `repo` block.
pub fn slim_repo(repo: &mut Value) {
    keep(repo, &REPO);
    for key in ["antiFeatures", "categories", "releaseChannels"] {
        if let Some(Value::Object(each)) = repo.get_mut(key) {
            for one in each.values_mut() {
                keep(one, &["name", "description"]);
            }
        }
    }
}

/// Lay a list of changes over what is there (RFC 7386).
pub fn merge(target: &mut Value, patch: Value) {
    match patch {
        Value::Object(patch) => {
            if !target.is_object() {
                *target = Value::Object(Map::new());
            }
            let Value::Object(map) = target else { return };
            for (key, value) in patch {
                if value.is_null() {
                    map.remove(&key);
                } else {
                    merge(map.entry(key).or_insert(Value::Null), value);
                }
            }
        }
        other => *target = other,
    }
}

/// The language codes a text given by language is looked up under, for a person
/// who reads `language` ("de", "pt-BR", "pt_BR"): theirs exactly, the plain
/// language, and any other country's form of it; then the same for English.
/// Repositories write `en-US`, `de`, `pt-BR`, `zh-CN`.
fn wanted<'a>(codes: impl Iterator<Item = &'a String>, language: &str) -> Option<&'a str> {
    let norm = |code: &str| code.replace('_', "-").to_ascii_lowercase();
    let language = norm(language);
    let plain = language.split('-').next().unwrap_or("").to_string();
    if plain.is_empty() {
        return None;
    }
    let mut keys: Vec<&str> = codes.map(String::as_str).collect();
    keys.sort_unstable();
    let exact = keys.iter().find(|key| norm(key) == language);
    let bare = keys.iter().find(|key| norm(key) == plain);
    // English without a country is American English where there is a choice: it
    // is what every repository writes first.
    let usual = keys.iter().find(|key| plain == "en" && norm(key) == "en-us");
    let kin = keys.iter().find(|key| norm(key).split('-').next() == Some(plain.as_str()));
    exact.or(bare).or(usual).or(kin).copied()
}

/// The (at most two) languages of a text that a person who reads `language` could
/// be shown: theirs and English. Where it is in neither, the first of what there
/// is, so that it is not left without a name.
fn worth_keeping(texts: &Map<String, Value>, language: &str) -> Vec<String> {
    let mut kept: Vec<String> = [wanted(texts.keys(), language), wanted(texts.keys(), "en-US")]
        .into_iter()
        .flatten()
        .map(str::to_string)
        .collect();
    kept.dedup();
    if kept.is_empty() {
        kept.extend(texts.keys().min().cloned());
    }
    kept
}

fn prune_texts(texts: Option<&mut Value>, language: &str, changes: bool) {
    if let Some(Value::Object(map)) = texts {
        // In a list of changes, what is taken away (`null`) stays said, and is not
        // among what there is to choose from.
        let given: Map<String, Value> =
            map.iter().filter(|(_, text)| !text.is_null()).map(|(code, _)| (code.clone(), Value::Null)).collect();
        let kept = worth_keeping(&given, language);
        map.retain(|key, text| kept.contains(key) || (changes && text.is_null()));
    }
}

/// Let go of every language of an app's texts but the person's and English.
/// [Where a text is in neither, one other language is kept in its place. If a later
/// list of changes takes that very language away while others remain, the text is
/// gone here until the index is next read whole: the others were not kept.]
pub fn prune(app: &mut Value, language: &str) {
    prune_as(app, language, false)
}

/// The same for an app as a list of changes has it, before it is laid over what is
/// kept: a list of changes carries every language of every text it touches, and
/// most of its weight is in those.
pub fn prune_changes(app: &mut Value, language: &str) {
    prune_as(app, language, true)
}

fn prune_as(app: &mut Value, language: &str, changes: bool) {
    if let Some(metadata) = app.get_mut("metadata") {
        for key in ["name", "summary", "description", "icon"] {
            prune_texts(metadata.get_mut(key), language, changes);
        }
        if let Some(screenshots) = metadata.get_mut("screenshots") {
            for key in SCREENSHOTS {
                prune_texts(screenshots.get_mut(key), language, changes);
            }
        }
    }
    if let Some(Value::Object(versions)) = app.get_mut("versions") {
        for version in versions.values_mut() {
            prune_texts(version.get_mut("whatsNew"), language, changes);
            if let Some(Value::Object(anti)) = version.get_mut("antiFeatures") {
                for reason in anti.values_mut() {
                    prune_texts(Some(reason), language, changes);
                }
            }
        }
    }
}

/// The same for the `repo` block.
pub fn prune_repo(repo: &mut Value, language: &str) {
    for key in ["name", "description", "icon"] {
        prune_texts(repo.get_mut(key), language, false);
    }
    for key in ["antiFeatures", "categories", "releaseChannels"] {
        if let Some(Value::Object(each)) = repo.get_mut(key) {
            for one in each.values_mut() {
                prune_texts(one.get_mut("name"), language, false);
                prune_texts(one.get_mut("description"), language, false);
            }
        }
    }
}

/// A text given by language, as kept: in the person's language where it is, else in
/// English, else in whatever it is in.
pub type Texts = BTreeMap<String, String>;

pub fn said<'a, T>(texts: &'a BTreeMap<String, T>, language: &str) -> Option<&'a T> {
    let key = wanted(texts.keys(), language).or_else(|| wanted(texts.keys(), "en-US"));
    key.and_then(|key| texts.get(key)).or_else(|| texts.values().next())
}

/// A field in a shape other than the one expected is read as nothing, and costs
/// that field alone, not the app.
fn lenient<'de, D, T>(from: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// A file a repository names: a picture, an APK.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct File {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default, deserialize_with = "lenient")]
    pub size: u64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Screenshots {
    #[serde(deserialize_with = "lenient")]
    pub phone: BTreeMap<String, Vec<File>>,
    #[serde(deserialize_with = "lenient")]
    pub tv: BTreeMap<String, Vec<File>>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Metadata {
    #[serde(deserialize_with = "lenient")]
    pub name: Texts,
    #[serde(deserialize_with = "lenient")]
    pub summary: Texts,
    #[serde(deserialize_with = "lenient")]
    pub description: Texts,
    #[serde(deserialize_with = "lenient")]
    pub icon: BTreeMap<String, File>,
    #[serde(deserialize_with = "lenient")]
    pub categories: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub added: u64,
    #[serde(rename = "lastUpdated", deserialize_with = "lenient")]
    pub updated: u64,
    #[serde(deserialize_with = "lenient")]
    pub license: Option<String>,
    #[serde(rename = "authorName", deserialize_with = "lenient")]
    pub author: Option<String>,
    #[serde(rename = "webSite", deserialize_with = "lenient")]
    pub website: Option<String>,
    #[serde(rename = "sourceCode", deserialize_with = "lenient")]
    pub source_code: Option<String>,
    #[serde(rename = "issueTracker", deserialize_with = "lenient")]
    pub issues: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub changelog: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub donate: Vec<String>,
    /// The certificate (its SHA-256) the app's versions are expected to be signed
    /// with, where the repository has versions signed by more than one.
    #[serde(rename = "preferredSigner", deserialize_with = "lenient")]
    pub preferred_signer: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub screenshots: Screenshots,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UsesSdk {
    #[serde(rename = "minSdkVersion", deserialize_with = "lenient")]
    pub min: u32,
    #[serde(rename = "targetSdkVersion", deserialize_with = "lenient")]
    pub target: u32,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Signer {
    #[serde(deserialize_with = "lenient")]
    pub sha256: Vec<String>,
    #[serde(rename = "hasMultipleSigners", deserialize_with = "lenient")]
    pub several: bool,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Feature {
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Manifest {
    #[serde(rename = "versionName", deserialize_with = "lenient")]
    pub name: String,
    #[serde(rename = "versionCode", deserialize_with = "lenient")]
    pub code: u64,
    #[serde(rename = "usesSdk", deserialize_with = "lenient")]
    pub sdk: Option<UsesSdk>,
    #[serde(rename = "maxSdkVersion", deserialize_with = "lenient")]
    pub max_sdk: Option<u32>,
    #[serde(deserialize_with = "lenient")]
    pub signer: Option<Signer>,
    /// Android's names for the processors it has code of its own for
    /// ("arm64-v8a"). None: it runs on any.
    #[serde(deserialize_with = "lenient")]
    pub nativecode: Vec<String>,
    /// What the device must have ("android.hardware.camera"). Only what the app
    /// marks as required is listed by the repository's tools.
    #[serde(deserialize_with = "lenient")]
    pub features: Vec<Feature>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Version {
    #[serde(deserialize_with = "lenient")]
    pub added: u64,
    #[serde(deserialize_with = "lenient")]
    pub file: File,
    #[serde(deserialize_with = "lenient")]
    pub manifest: Manifest,
    /// "Beta" and the like. None: an ordinary release.
    #[serde(rename = "releaseChannels", deserialize_with = "lenient")]
    pub channels: Vec<String>,
    /// Each anti-feature's id, with the repository's reason for it by language.
    #[serde(rename = "antiFeatures", deserialize_with = "lenient")]
    pub anti_features: BTreeMap<String, Texts>,
    #[serde(rename = "whatsNew", deserialize_with = "lenient")]
    pub whats_new: Texts,
}

impl Version {
    /// A file that can be offered: an APK inside the repository, with its checksum.
    /// Nothing is ever offered without one.
    pub fn offerable(&self) -> bool {
        in_repository(&self.file.name)
            && self.file.name.to_ascii_lowercase().ends_with(".apk")
            && is_sha256(&self.file.sha256)
            && self.manifest.code > 0
    }

    /// Not an ordinary release: in a channel of its own (F-Droid's "Beta").
    pub fn test_build(&self) -> bool {
        !self.channels.is_empty()
    }
}

/// One app, as kept.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Package {
    #[serde(deserialize_with = "lenient")]
    pub metadata: Metadata,
    #[serde(deserialize_with = "lenient")]
    pub versions: BTreeMap<String, Version>,
}

impl Package {
    /// Its versions that can be offered, newest first. Where the repository says
    /// which certificate the app is expected to be signed with and has versions
    /// signed with it, only those: the others (an old key, a second build) would
    /// not update the first. [Which certificate the copy on the device has is not
    /// asked here: see `super::signer_matches`.]
    pub fn offered(&self) -> Vec<&Version> {
        let mut versions: Vec<&Version> = self.versions.values().filter(|version| version.offerable()).collect();
        if let Some(preferred) = self.metadata.preferred_signer.as_deref().filter(|signer| !signer.is_empty()) {
            let by = |version: &&Version| {
                version.manifest.signer.as_ref().is_some_and(|signer| signer.sha256.iter().any(|sha| sha == preferred))
            };
            if versions.iter().any(by) {
                versions.retain(by);
            }
        }
        versions.sort_by(|a, b| b.manifest.code.cmp(&a.manifest.code).then_with(|| a.file.name.cmp(&b.file.name)));
        versions
    }
}

/// The `repo` block, as kept.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RepoInfo {
    #[serde(deserialize_with = "lenient")]
    pub name: Texts,
    #[serde(deserialize_with = "lenient")]
    pub description: Texts,
    #[serde(deserialize_with = "lenient")]
    pub address: String,
    #[serde(rename = "antiFeatures", deserialize_with = "lenient")]
    pub anti_features: BTreeMap<String, Named>,
    #[serde(deserialize_with = "lenient")]
    pub categories: BTreeMap<String, Named>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Named {
    #[serde(deserialize_with = "lenient")]
    pub name: Texts,
    #[serde(deserialize_with = "lenient")]
    pub description: Texts,
}

/// Read an index, or a list of changes, as it streams by: the `repo` block is
/// handed to `on_repo`, and each app in turn to `on_app` with its id (in a list of
/// changes an app taken away comes as `null`). Never more than one app is held.
pub fn stream<R: std::io::Read>(
    from: R,
    on_repo: &mut dyn FnMut(Value),
    on_app: &mut dyn FnMut(String, Value) -> Result<()>,
) -> Result<()> {
    struct Top<'a> {
        on_repo: &'a mut dyn FnMut(Value),
        on_app: &'a mut dyn FnMut(String, Value) -> Result<()>,
    }
    impl<'de> Visitor<'de> for Top<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("an index with repo and packages") // (not shown)
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<(), A::Error> {
            while let Some(key) = map.next_key::<String>()? {
                match key.as_str() {
                    "repo" => (self.on_repo)(map.next_value::<Value>()?),
                    "packages" => map.next_value_seed(Apps(&mut *self.on_app))?,
                    _ => {
                        map.next_value::<serde::de::IgnoredAny>()?;
                    }
                }
            }
            Ok(())
        }
    }
    impl<'de> DeserializeSeed<'de> for Top<'_> {
        type Value = ();
        fn deserialize<D: serde::Deserializer<'de>>(self, from: D) -> std::result::Result<(), D::Error> {
            from.deserialize_map(self)
        }
    }
    struct Apps<'a>(&'a mut dyn FnMut(String, Value) -> Result<()>);
    impl<'de> Visitor<'de> for Apps<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("apps by id") // (not shown)
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<(), A::Error> {
            while let Some(id) = map.next_key::<String>()? {
                let app = map.next_value::<Value>()?;
                (self.0)(id, app).map_err(serde::de::Error::custom)?;
            }
            Ok(())
        }
        // A list of changes that touches no app may say `null`.
        fn visit_unit<E>(self) -> std::result::Result<(), E> {
            Ok(())
        }
    }
    impl<'de> DeserializeSeed<'de> for Apps<'_> {
        type Value = ();
        fn deserialize<D: serde::Deserializer<'de>>(self, from: D) -> std::result::Result<(), D::Error> {
            from.deserialize_any(self)
        }
    }
    let mut reader = serde_json::Deserializer::from_reader(std::io::BufReader::with_capacity(64 * 1024, from));
    Top { on_repo, on_app }.deserialize(&mut reader)?;
    Ok(())
}
