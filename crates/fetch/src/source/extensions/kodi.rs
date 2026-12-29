//! Kodi's own list of add-ons, at mirrors.kodi.tv: one file for each release of Kodi, which
//! Kodi reads itself (`addons.xml.gz`, 2 MB, and 20 MB unpacked). Its address leads to one of
//! the mirrors Kodi's servers choose, so the checksum is asked of those servers themselves
//! (the same address with `?sha256`). \[Seen on 2026-12-29: 2393 entries.\]
//!
//! It is fetched once a day at most, and only for somebody who asks for Kodi's add-ons or
//! has Kodi. Kodi itself finds and fetches the version for its own release: what is read here
//! is only what is shown.

use super::{some, Entry};
use crate::addons::apps::{Key, Site, KODIS};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::platform::{Arch, Os, Platform};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

/// The release whose list is read, by its name: Kodi 21.
pub const RELEASE: &str = "omega"; // (not shown)
const HOST: &str = "https://mirrors.kodi.tv/addons"; // (not shown)
const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// What a person uses for itself. The rest are parts of others, or files for one language.
const KINDS: &[&str] = &[
    // (not shown)
    "xbmc.python.pluginsource",
    "xbmc.python.script",
    "xbmc.python.weather",
    "xbmc.python.lyrics",
    "xbmc.service",
    "xbmc.subtitle.module",
    "xbmc.ui.screensaver",
    "xbmc.player.musicviz",
    "xbmc.gui.skin",
    "xbmc.webinterface",
    "xbmc.metadata.scraper.movies",
    "xbmc.metadata.scraper.tvshows",
    "xbmc.metadata.scraper.albums",
    "xbmc.metadata.scraper.artists",
    "xbmc.metadata.scraper.musicvideos",
    "kodi.context.item",
    "kodi.pvrclient",
    "kodi.gameclient",
    "kodi.resource.images",
    "kodi.resource.uisounds",
];

pub(super) struct List {
    file: PathBuf,
    read: Mutex<Option<Vec<Entry>>>,
}

fn unescaped(text: &str) -> String {
    let text = text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'");
    text.replace("&#10;", "\n").replace("&#39;", "'").replace("&amp;", "&")
}

/// Of a tag's inside: `version="1.0"`.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    some(tag[start..].split('"').next().map(unescaped))
}

/// What the first `<name ...>` holds whose tag has `with` in it.
fn element(text: &str, name: &str, with: &str) -> Option<String> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        rest = &rest[at + open.len()..];
        let tag = rest.split('>').next()?;
        let whole = tag.is_empty() || tag.starts_with([' ', '\n', '\t']);
        if whole && tag.contains(with) && !tag.ends_with('/') {
            return some(rest[tag.len() + 1..].split(close.as_str()).next().map(unescaped));
        }
    }
    None
}

/// Kodi's own marks in a text, `[CR]` for a new line and `[B]` for bold.
fn plain(text: &str) -> String {
    let text = text.replace("[CR]", "\n");
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find('[') {
        out.push_str(&rest[..at]);
        let mark = rest[at + 1..].split(']').next().unwrap_or_default();
        let word = mark.trim_start_matches('/').split([' ', '=']).next().unwrap_or_default();
        let known = ["B", "I", "COLOR", "LIGHT", "UPPERCASE", "LOWERCASE", "CAPITALIZE"].contains(&word); // (not shown)
        let skip = if known && rest[at + 1..].contains(']') { at + mark.len() + 2 } else { at + 1 };
        if !known {
            out.push('[');
        }
        rest = &rest[skip..];
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// Is it for this device, by the words Kodi has for them?
fn fits(platforms: &str, platform: &Platform) -> bool {
    let (os, arch) = match (platform.os, platform.arch) {
        (Os::Windows, Arch::X86_64) => ("windows", "windows-x86_64"), // (not shown)
        (Os::Windows, Arch::X86) => ("windows", "windows-i686"),      // (not shown)
        (Os::MacOs, Arch::Aarch64) => ("osx", "osx-arm64"),           // (not shown)
        (Os::MacOs, _) => ("osx", "osx-x86_64"),                      // (not shown)
        (Os::Linux, _) => ("linux", "linux"),                         // (not shown)
        _ => return false,
    };
    platforms.split_whitespace().any(|one| one == "all" || one == os || one == arch)
    // (not shown)
}

fn entry(one: &str, platform: &Platform) -> Option<Entry> {
    let tag = one.split('>').next()?;
    let (id, version) = (attribute(tag, "id")?, attribute(tag, "version")?);
    let key = Key { site: Site::Kodi, whose: KODIS, name: &id }.id();
    let kinds: Vec<String> = one.split("<extension").skip(1).filter_map(|part| attribute(part, "point")).collect();
    let about = one.split("<extension").find(|part| part.contains("xbmc.addon.metadata"))?;
    if !kinds.first().is_some_and(|kind| KINDS.contains(&kind.as_str()))
        || !fits(&element(about, "platform", "").unwrap_or("all".into()), platform)
        || about.contains("<broken")
        || about.contains("<lifecyclestate")
    {
        return None;
    }
    let mut entry = Entry::new(&Key::read(&key.key)?, &plain(&attribute(tag, "name")?));
    let english = |name: &str| {
        let said = ["en_GB", "en_US", "en"].iter().find_map(|lang| element(about, name, &format!("\"{lang}\""))); // (not shown)
        said.or_else(|| element(about, name, "")).map(|text| plain(&text))
    };
    entry.version = Some(version);
    entry.size = element(about, "size", "").and_then(|size| size.parse().ok());
    entry.about = english("description");
    entry.app.summary = english("summary").unwrap_or_default();
    entry.app.author = attribute(tag, "provider-name").unwrap_or_default();
    entry.app.license = element(about, "license", "");
    let picture = |path: String| {
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/');
        let safe = path.chars().all(plain) && !path.contains("..") && !path.starts_with('/');
        safe.then(|| format!("{HOST}/{RELEASE}/{id}/{path}"))
    };
    entry.app.icon_url = element(about, "icon", "").and_then(picture);
    entry.pictures = about
        .split("<screenshot>")
        .skip(1)
        .filter_map(|part| picture(part.split('<').next()?.trim().to_string()))
        .collect();
    let link = |what, name| Some((what, element(about, name, "").filter(|url| super::https(url))?));
    entry.app.links = [link("website", "website"), link("source", "source"), link("help", "forum")] // (not shown)
        .into_iter()
        .flatten()
        .collect();
    Some(entry)
}

/// Every add-on in the list that a person on this device can use, in its own order.
pub(super) fn read(xml: &str, platform: &Platform) -> Vec<Entry> {
    let mut seen = std::collections::HashSet::new();
    let each = xml.split("<addon ").skip(1).map(|one| format!(" {}", one.split("</addon>").next().unwrap_or(one)));
    each.filter_map(|one| entry(&one, platform)).filter(|entry| seen.insert(entry.app.id.clone())).collect()
}

impl List {
    pub(super) fn kept_in(file: PathBuf) -> List {
        List { file, read: Mutex::new(None) }
    }

    fn is_new(&self) -> bool {
        let written = std::fs::metadata(&self.file).and_then(|file| file.modified()).ok();
        written.and_then(|at| at.elapsed().ok()).is_some_and(|age| age < A_DAY)
    }

    fn fetch(&self, http: &dyn Http) -> Result<()> {
        let list = format!("{HOST}/{RELEASE}/addons.xml.gz"); // (not shown)
        let said = http.get(&format!("{list}?sha256"))?; // (not shown)
        let expected = said.split_whitespace().next().unwrap_or_default().to_string();
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let part = self.file.with_extension(format!("part-{}", std::process::id())); // (not shown)
        let actual = http.download_for_cache(&list, &part, &mut |done, _| done < 64 * 1024 * 1024)?;
        if !actual.eq_ignore_ascii_case(&expected) {
            let _ = std::fs::remove_file(&part);
            return Err(Error::DigestMismatch { expected, actual });
        }
        Ok(std::fs::rename(&part, &self.file)?)
    }

    /// The list, from the disk where it is of today. One that is older is better than none.
    pub(super) fn read(&self, http: &dyn Http, platform: &Platform) -> Result<Vec<Entry>> {
        // (Held while it is fetched, so that two who ask at once do not both fetch it.)
        let mut kept = self.read.lock().unwrap_or_else(|gone| gone.into_inner());
        let mut fetched = Ok(());
        if !self.is_new() {
            fetched = self.fetch(http);
            if fetched.is_ok() {
                *kept = None;
            }
        }
        if let Some(all) = kept.as_ref() {
            return Ok(all.clone());
        }
        let Some(xml) = crate::appstream::read_maybe_gz(&self.file) else {
            fetched?;
            return Err(Error::Parse("Kodi's list of add-ons can't be read.".to_string()));
        };
        let all = read(&xml, platform);
        *kept = Some(all.clone());
        Ok(all)
    }
}
