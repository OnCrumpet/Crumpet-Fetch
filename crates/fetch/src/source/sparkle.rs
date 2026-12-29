//! Newer versions of the apps already on a Mac, from their makers' own feeds.
//!
//! Most Mac apps that are not from the App Store carry Sparkle, a framework that keeps
//! them up to date: the app says in its `Info.plist` where its maker publishes a list of
//! its versions (`SUFeedURL`) and the key each is signed with (`SUPublicEDKey`). The same
//! two are enough to update it from here, without it being open.
//! <https://sparkle-project.org/documentation/publishing/>
//!
//! Only an app with such a key is looked after: the signature is what says that a file is
//! its maker's, whatever server it came from. An app that finds out its feed as it runs
//! says nothing here, and goes on updating itself.
//!
//! Nothing can be found or installed new this way: an app not on this Mac has no feed that
//! is known.

use super::{OnDevice, Source};
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, Os, Platform};
use crate::version::compare_deb;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// An app on this Mac that says where its updates are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub path: PathBuf,
    /// Its bundle's identifier ("com.example.Harbor").
    pub bundle: String,
    pub name: String,
    /// The version people read, and the one its maker counts by, which decides.
    pub version: String,
    pub build: String,
    /// Where its maker's list of versions is.
    pub feed: String,
    /// The key its updates are signed with, in Base64.
    pub key: String,
}

/// A version its maker offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub build: String,
    pub url: String,
    pub size: u64,
    /// Over the whole file, in Base64.
    pub signature: String,
    /// The maker has the person choose it when they come from as old a version as is here: a
    /// step up that may need a new licence, most often.
    pub asks: bool,
    published: String,
    notes: String,
}

/// What a feed has for the app that is here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Newer {
    /// This version, which can be put in here.
    Offered(Box<Offer>),
    /// A newer one that cannot: it needs a newer macOS or another processor, comes with an
    /// installer of its own, or is not signed in a way that can be checked. Its version.
    NotForHere(String),
    Nothing,
}

/// The texts at the top of a property list written as XML, and its yes-or-nos as "true".
fn property_list(xml: &str) -> BTreeMap<String, String> {
    let (mut found, mut depth, mut key) = (BTreeMap::new(), 0, None::<String>);
    let mut rest = xml;
    while let Some(at) = rest.find('<') {
        let Some(end) = rest[at..].find('>') else { break };
        let tag = &rest[at + 1..at + end];
        rest = &rest[at + end + 1..];
        let text = |rest: &str| unescape(rest.split('<').next().unwrap_or_default().trim());
        match tag {
            "dict" | "array" => {
                depth += 1;
                key = None;
            }
            "/dict" | "/array" => depth -= 1,
            "key" if depth == 1 => key = Some(text(rest)),
            "string" if depth == 1 => {
                if let Some(key) = key.take() {
                    found.insert(key, text(rest));
                }
            }
            "true/" if depth == 1 => {
                if let Some(key) = key.take() {
                    found.insert(key, "true".to_string()); // (not shown)
                }
            }
            _ => {}
        }
    }
    found
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// The app at `path` (a `.app` folder), where it is one that says where its updates are.
pub fn installed_at(path: &Path) -> Option<Installed> {
    // The App Store updates what came from it.
    if path.join("Contents/_MASReceipt").exists() {
        return None;
    }
    let file = path.join("Contents/Info.plist"); // (not shown)
    let mut bytes = std::fs::read(&file).ok()?;
    // Half of all apps have it packed: macOS has a tool that writes it out.
    if bytes.starts_with(b"bplist") {
        let mut unpack = std::process::Command::new("/usr/bin/plutil");
        unpack.args(["-convert", "xml1", "-o", "-"]).arg(&file).stdin(std::process::Stdio::null()); // (not shown)
        bytes = unpack.output().ok().filter(|out| out.status.success())?.stdout;
    }
    let said = property_list(&String::from_utf8_lossy(&bytes));
    let say = |name: &str| said.get(name).filter(|text| !text.is_empty()).cloned();
    let build = say("CFBundleVersion")?; // (not shown)
    let app = Installed {
        bundle: say("CFBundleIdentifier")?, // (not shown)
        name: path.file_stem()?.to_str()?.to_string(),
        version: say("CFBundleShortVersionString").unwrap_or_else(|| build.clone()), // (not shown)
        build,
        feed: say("SUFeedURL").filter(|url| url.starts_with("https://"))?, // (not shown)
        key: say("SUPublicEDKey").filter(|key| crate::b64::decode(key).is_some_and(|key| key.len() == 32))?, // (not shown)
        path: path.to_path_buf(),
    };
    crate::model::valid_key(SourceKind::Sparkle, &app.bundle).then_some(app)
}

/// Is `signature` one over `file` by the maker whose key the app carries?
#[cfg(feature = "net")]
pub fn is_the_makers(key: &str, file: &[u8], signature: &str) -> bool {
    use aws_lc_rs::signature::{UnparsedPublicKey, ED25519};
    let (Some(key), Some(signature)) = (crate::b64::decode(key), crate::b64::decode(signature)) else { return false };
    key.len() == 32 && UnparsedPublicKey::new(&ED25519, key).verify(file, &signature).is_ok()
}

/// (Without the network there is no update to check, and nothing to check it with.)
#[cfg(not(feature = "net"))]
pub fn is_the_makers(_: &str, _: &[u8], _: &str) -> bool {
    false
}

/// What is between `<name …>` and `</name>` in `text`, as it is written.
fn inside<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    loop {
        let at = from + text[from..].find(&format!("<{name}"))?;
        let rest = &text[at + name.len() + 1..];
        from = at + 1;
        // (Not `<titles>` for `<title>`, nor one that is empty.)
        if !rest.starts_with(['>', ' ', '\t', '\r', '\n']) {
            continue;
        }
        let open = rest.find('>')?;
        if rest[..open].ends_with('/') {
            return Some("");
        }
        let body = &rest[open + 1..];
        return Some(&body[..body.find(&format!("</{name}>"))?]);
    }
}

fn words(text: &str) -> String {
    let text = text.trim();
    match text.strip_prefix("<![CDATA[").and_then(|text| text.strip_suffix("]]>")) {
        Some(plain) => plain.trim().to_string(),
        None => unescape(text),
    }
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    tag.split_ascii_whitespace().next()?;
    ['"', '\''].iter().find_map(|quote| {
        let begin = format!("{name}={quote}");
        let at = tag.match_indices(&begin).find(|(at, _)| tag[..*at].ends_with(|c: char| c.is_ascii_whitespace()))?.0;
        let value = &tag[at + begin.len()..];
        Some(unescape(&value[..value.find(*quote)?]))
    })
}

/// A text without what stands from `open` to `close`, wherever that is.
fn without(text: &str, open: &str, close: &str) -> String {
    let (mut left, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find(open) {
        left.push_str(&rest[..at]);
        match rest[at..].find(close) {
            Some(end) => rest = &rest[at + end + close.len()..],
            None => return left,
        }
    }
    left + rest
}

/// This Mac, as a feed asks about it.
#[derive(Debug, Clone, Copy)]
pub struct Mac {
    arch: Arch,
    macos: Option<(u32, u32)>,
}

impl Mac {
    pub fn of(platform: &Platform) -> Mac {
        Mac { arch: platform.arch, macos: platform.macos }
    }

    fn is_at_least(&self, wanted: &str) -> bool {
        match (self.macos, crate::platform::macos_version(wanted)) {
            (Some(here), Some(wanted)) => here >= wanted,
            // (Not known is not a yes: the app would not start.)
            _ => false,
        }
    }
}

/// Which of two versions, as a maker counts them, comes later.
fn order(a: &str, b: &str) -> Ordering {
    crate::version::compare(a, b).unwrap_or_else(|| compare_deb(a, b))
}

/// The newest version in a feed that is newer than the one here, for this Mac and signed.
/// Not one its maker keeps for people who asked for tests (a channel), nor one that is
/// only to be read about. An error where the feed names no version at all, as a page that
/// says "back soon" does: nothing is known then, least of all that this is the newest.
fn newer_in(feed: &str, here: &Installed, mac: Mac) -> Result<Newer> {
    let feed = without(feed, "<!--", "-->");
    let mut newest: Option<Offer> = None;
    let mut not_for_here: Option<(String, String)> = None;
    let mut names_a_version = false;
    for item in feed.split("<item").skip(1) {
        let item = item.split("</item>").next().unwrap_or_default();
        // (The changes from one version to the next have files of their own.)
        let item = without(item, "<sparkle:deltas", "</sparkle:deltas>"); // (not shown)
        let say = |name: &str| inside(&item, name).map(words).filter(|text| !text.is_empty());
        let for_all = say("sparkle:channel").is_none() && !item.contains("<sparkle:informationalUpdate"); // (not shown)
        let files = item.split("<enclosure").skip(1).filter_map(|rest| rest.split('>').next());
        let mut files = files.filter(|file| attribute(file, "sparkle:os").is_none_or(|os| os == "macos")); // (not shown)
        let file = files.next();
        // (Older feeds say the version with the file.)
        let said = |name: &str| say(name).or_else(|| file.and_then(|file| attribute(file, name)));
        let Some(build) = said("sparkle:version") else { continue }; // (not shown)
        names_a_version = true;
        if !for_all || order(&build, &here.build) != Ordering::Greater {
            continue;
        }
        let shown = said("sparkle:shortVersionString").unwrap_or_else(|| build.clone()); // (not shown)
        let fits = say("sparkle:minimumSystemVersion").is_none_or(|least| mac.is_at_least(&least)) // (not shown)
            && say("sparkle:maximumSystemVersion") // (not shown)
                .and_then(|most| Some(crate::platform::macos_version(&most)? >= mac.macos?))
                .unwrap_or(true)
            && say("sparkle:minimumUpdateVersion") // (not shown)
                .is_none_or(|least| order(&here.build, &least) != Ordering::Less)
            && say("sparkle:hardwareRequirements") // (not shown)
                .is_none_or(|needs| !needs.contains("arm64") || mac.arch == Arch::Aarch64);
        // (A file for another system only is no news for a Mac.)
        let Some(file) = file else { continue };
        // (An installer for the whole Mac is the app's own to open: it asks for the password.)
        let packed = attribute(file, "url").unwrap_or_default(); // (not shown)
        let packed = packed.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
        let is_installer = packed.ends_with(".pkg") || packed.ends_with(".mpkg") // (not shown)
            || attribute(file, "sparkle:installationType").is_some_and(|kind| kind != "application"); // (not shown)
        let offer = (|| {
            Some(Offer {
                version: shown.clone(),
                url: attribute(file, "url").filter(|url| url.starts_with("https://"))?, // (not shown)
                signature: attribute(file, "sparkle:edSignature")?,                     // (not shown)
                size: attribute(file, "length").and_then(|size| size.trim().parse().ok()).unwrap_or(0), // (not shown)
                published: say("pubDate").and_then(|date| day(&date)).unwrap_or_default(),
                notes: say("description").map(|notes| crate::news::without_tags(&notes)).unwrap_or_default(),
                asks: say("sparkle:minimumAutoupdateVersion") // (not shown)
                    .is_some_and(|least| order(&here.build, &least) == Ordering::Less),
                build: build.clone(),
            })
        })();
        match offer.filter(|_| fits && !is_installer) {
            Some(offer) => {
                if newest.as_ref().is_none_or(|best| order(&offer.build, &best.build) == Ordering::Greater) {
                    newest = Some(offer);
                }
            }
            None => {
                if not_for_here.as_ref().is_none_or(|(best, _)| order(&build, best) == Ordering::Greater) {
                    not_for_here = Some((build, shown));
                }
            }
        }
    }
    match (newest, not_for_here) {
        (Some(offer), _) => Ok(Newer::Offered(Box::new(offer))),
        (None, Some((_, version))) => Ok(Newer::NotForHere(version)),
        (None, None) if names_a_version => Ok(Newer::Nothing),
        (None, None) => Err(Error::NotFound("Its maker's list of versions could not be read.".to_string())),
    }
}

/// "2026-12-08" of a feed's date.
fn day(date: &str) -> Option<String> {
    Some(crate::model::date_from_unix(crate::news::moment(date)?)).filter(|day| !day.is_empty())
}

/// What its maker offers now that is newer than the one here.
pub fn offered(http: &dyn Http, here: &Installed, mac: Mac) -> Result<Newer> {
    newer_in(&http.get(&here.feed)?, here, mac)
}

/// Where a Mac keeps apps: everybody's, and the person's own.
pub fn folders() -> Vec<PathBuf> {
    let own = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications")); // (not shown)
    [PathBuf::from("/Applications")].into_iter().chain(own).collect() // (not shown)
}

/// The apps in these folders, and in the ones makers put theirs in there.
fn apps_in(folders: &[PathBuf]) -> Vec<PathBuf> {
    fn look(folder: &Path, deeper: bool, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            // (A link leads to one that is somewhere else, and not ours to replace.)
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if hidden || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            if path.extension().is_some_and(|ending| ending == "app") {
                found.push(path);
            } else if deeper {
                look(&path, false, found);
            }
        }
    }
    let mut paths = Vec::new();
    folders.iter().for_each(|folder| look(folder, true, &mut paths));
    paths
}

/// The app on this Mac whose bundle's identifier is `bundle`.
pub fn find(bundle: &str) -> Result<Installed> {
    let mut apps = apps_in(&folders()).into_iter().filter_map(|path| installed_at(&path));
    apps.find(|app| app.bundle == bundle).ok_or_else(gone)
}

fn gone() -> Error {
    Error::NotFound("This app is not on this Mac any more.".to_string())
}

/// When an app's `Info.plist` was written, and what it said.
type Read = (Option<SystemTime>, Option<Installed>);

pub struct Sparkle {
    http: Arc<dyn Http>,
    folders: Vec<PathBuf>,
    mac: Mac,
    /// What was read of each app, and when its `Info.plist` was written then.
    known: Mutex<BTreeMap<PathBuf, Read>>,
}

impl Sparkle {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Sparkle {
        Sparkle { http, folders: folders(), mac: Mac::of(platform), known: Mutex::default() }
    }

    /// Look for apps in these folders instead (a test's).
    pub fn in_folders(mut self, folders: Vec<PathBuf>) -> Sparkle {
        self.folders = folders;
        self
    }

    fn all(&self) -> Vec<Installed> {
        let paths = apps_in(&self.folders);
        let mut known = self.known.lock().unwrap();
        known.retain(|path, _| paths.contains(path));
        let mut found: Vec<Installed> = Vec::new();
        for path in paths {
            let written = std::fs::metadata(path.join("Contents/Info.plist")).and_then(|file| file.modified()).ok(); // (not shown)
            let fresh = known.get(&path).filter(|(at, _)| *at == written).map(|(_, app)| app.clone());
            let app = fresh.unwrap_or_else(|| {
                let app = installed_at(&path);
                known.insert(path, (written, app.clone()));
                app
            });
            // (Of two copies the first: the one for everybody.)
            found.extend(app.filter(|app| !found.iter().any(|other| other.bundle == app.bundle)));
        }
        found
    }

    fn installed(&self, bundle: &str) -> Result<Installed> {
        self.all().into_iter().find(|app| app.bundle == bundle).ok_or_else(gone)
    }

    fn offer(&self, here: &Installed) -> Result<Newer> {
        offered(self.http.as_ref(), here, self.mac)
    }

    fn found(&self, app: &Installed) -> AppSummary {
        let mut found = AppSummary::new(AppId::new(SourceKind::Sparkle, app.bundle.clone()), app.name.clone());
        found.installed_version = Some(app.version.clone());
        // (Where its maker is, as near as the app says: the feed's own site.)
        let host = app.feed.trim_start_matches("https://").split('/').next().unwrap_or_default();
        found.homepage = format!("https://{host}/");
        found
    }
}

impl Source for Sparkle {
    fn kind(&self) -> SourceKind {
        SourceKind::Sparkle
    }

    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::MacOs
    }

    fn installed_apps(&self) -> Vec<OnDevice> {
        let apps = self.all().into_iter();
        apps.map(|app| OnDevice { key: app.bundle, name: app.name, offered: true, entry: Some(app.path) }).collect()
    }

    fn on_device(&self, key: &str) -> Option<(String, Option<PathBuf>)> {
        self.installed(key).ok().map(|app| (app.version, Some(app.path)))
    }

    /// Nothing is found here that is not on the Mac already, and that is in the library.
    fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
        Ok(Vec::new())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        self.installed(key).map(|app| self.found(&app))
    }

    /// The version its maker offers, none where there is no newer one. A newer one that is
    /// not for this Mac is there without a file, so that nobody is told that they have the
    /// newest.
    /// [Which is newer goes by the maker's own count, which people do not see: two builds
    /// of "1.5" are told apart here, and then shown with it.]
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let here = self.installed(key)?;
        let offer = match self.offer(&here)? {
            Newer::Offered(offer) => *offer,
            Newer::NotForHere(version) => {
                return Ok(vec![Release {
                    version,
                    published: String::new(),
                    prerelease: false,
                    downloads: None,
                    notes: String::new(),
                    assets: Vec::new(),
                }])
            }
            Newer::Nothing => return Ok(Vec::new()),
        };
        Ok(vec![Release {
            version: shown(&here, &offer),
            published: offer.published,
            prerelease: false,
            downloads: None,
            notes: offer.notes,
            assets: vec![Asset {
                name: here.name,
                size: offer.size,
                url: offer.url,
                digest: None,
                info: Some(AssetInfo {
                    format: if offer.asks { Format::MacUpgrade } else { Format::MacUpdate },
                    os: TargetOs::Known(Os::MacOs),
                    arch: TargetArch::Any,
                    libc: None,
                    tv: false,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            }],
        }])
    }

    fn versions(&self, keys: &[String]) -> Vec<(String, String)> {
        let all = self.all();
        let asked = keys.iter().filter_map(|key| all.iter().find(|app| app.bundle == *key));
        let newest = |app: &Installed| match self.offer(app).ok()? {
            Newer::Offered(offer) => Some((app.bundle.clone(), shown(app, &offer))),
            _ => Some((app.bundle.clone(), app.version.clone())),
        };
        asked.filter_map(newest).collect()
    }
}

/// How the offered version is written, so that it is not taken for the one here (see
/// `version::offers_newer`).
fn shown(here: &Installed, offer: &Offer) -> String {
    match offer.version != here.version {
        true => offer.version.clone(),
        false => format!("{}-{}", offer.version, offer.build),
    }
}

#[cfg(test)]
mod tests;
