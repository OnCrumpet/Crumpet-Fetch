//! `crumpet.json`: what an app's makers say about it, in a file of their own project.
//!
//! A project on a code host says little that a store can use: a repository name for a
//! title, one line, and files whose names may not say what they are for. Its makers can
//! put a `crumpet.json` at the top of the project (or in `.github/`) that says the rest
//! (`docs/CRUMPET-JSON.md` has the format). Nobody needs to write one, and nobody has to
//! be asked: it is read where the project is already found.
//!
//! It describes, and that is all. It cannot make anything look safer than it is, put a
//! file on a device that the file's own name says it is not for, take another app's
//! name, or name another listing as its own unless that listing names the project too.

use crate::asset::{classify, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::model::{AppId, AppSummary, Controls, Release};
use crate::platform::{Arch, Os};
use serde::Deserialize;
use std::collections::BTreeMap;

/// What the file is called, and the two places it may be in, the first one there first.
pub const FILE: &str = "crumpet.json"; // (not shown)
pub(crate) const PLACES: [&str; 2] = [FILE, ".github/crumpet.json"]; // (not shown)
/// The version of the format this reads.
pub const FORMAT: u32 = 1;

const AT_MOST: usize = 256 << 10;
const PICTURES_AT_MOST: usize = 10;
const LISTINGS_AT_MOST: usize = 5;

/// The file, as its makers wrote it. What it does not know is passed over.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Makers {
    format: u32,
    name: String,
    summary: String,
    description: String,
    /// Pictures lie in the project itself, by their path from its top.
    icon: String,
    screenshots: Vec<String>,
    categories: Vec<String>,
    min_age: Option<u8>,
    /// "remote", "gamepad", "touch": what it can be worked with besides a mouse and
    /// keyboard.
    controls: Vec<String>,
    links: BTreeMap<String, String>,
    /// Which system and processor a file is for, by its name (`*` stands for anything,
    /// such as the version).
    files: BTreeMap<String, MadeFor>,
    /// The same app at other sources ("flathub:org.example.App").
    listings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct MadeFor {
    os: String,
    arch: String,
}

/// Read the file. One of a newer format is not guessed at.
pub fn read(text: &str) -> Result<Makers> {
    let not_read = |why: String| Error::Unsupported(format!("This crumpet.json can't be read: {why}")); // (not shown)
    if text.len() > AT_MOST {
        return Err(not_read("it is larger than 256 KB".into())); // (not shown)
    }
    let makers: Makers = serde_json::from_str(text).map_err(|e| not_read(e.to_string()))?;
    if makers.format > FORMAT {
        let why = format!("it is of format {}, and this reads {FORMAT}", makers.format); // (not shown)
        return Err(not_read(why));
        // (not shown)
    }
    Ok(makers)
}

impl Makers {
    /// Put what they say in the place of what the code host had. `address` makes a path
    /// in the project an address to fetch it from.
    pub(crate) fn describe(&self, app: &mut AppSummary, address: impl Fn(&str) -> Option<String>) {
        if is_its_own_name(&self.name, &app.id.key) {
            app.name = self.name.trim().to_string();
        }
        if !self.summary.trim().is_empty() {
            app.summary = one_line(&self.summary, 200);
        }
        if let Some(icon) = picture(&self.icon).and_then(address) {
            app.icon_url = Some(icon);
        }
        let known: Vec<_> = self.categories.iter().filter_map(|key| crate::categories::by_key(key)).collect();
        if !known.is_empty() {
            app.categories = known.iter().map(|category| category.key).take(2).collect();
        }
        // Only ever to an older age than is already known: a family goes by it.
        app.min_age = app.min_age.max(self.min_age);
        app.adult |= app.min_age.is_some_and(|age| age >= 18);
        app.controls.join(self.controls());
        for kind in LINKS {
            let Some(url) = self.links.get(kind).filter(|url| https(url)) else { continue };
            app.links.retain(|(known, _)| *known != kind);
            app.links.push((kind, url.clone()));
        }
    }

    fn controls(&self) -> Controls {
        let says = |what: &str| self.controls.iter().any(|said| said == what);
        Controls {
            remote: says("remote"),   // (not shown)
            gamepad: says("gamepad"), // (not shown)
            touch: says("touch"),     // (not shown)
            ..Controls::default()
        }
    }

    /// Their longer words about it.
    pub fn description(&self) -> Option<&str> {
        Some(self.description.trim()).filter(|text| !text.is_empty())
    }

    pub(crate) fn screenshots(&self) -> impl Iterator<Item = &str> {
        self.screenshots.iter().filter_map(|path| picture(path)).take(PICTURES_AT_MOST)
    }

    /// Say what each file is for where its name leaves that open. What a name does say
    /// stands: a file named for Windows is never offered on Linux on their word.
    pub(crate) fn place(&self, releases: &mut [Release]) {
        if self.files.is_empty() {
            return;
        }
        for asset in releases.iter_mut().flat_map(|release| &mut release.assets).filter(|asset| asset.info.is_none()) {
            let Some((_, made_for)) = self.files.iter().find(|(pattern, _)| fits(pattern, &asset.name)) else {
                continue;
            };
            let Some(mut info) = classify(&asset.name) else { continue };
            let (os, arch) = (system(&made_for.os), processor(&made_for.arch));
            let mut told = false;
            if let (TargetOs::Unknown, Some(os)) = (&info.os, os) {
                info.os = TargetOs::Known(os);
                told = true;
            }
            if let (TargetArch::Unknown, Some(arch)) = (&info.arch, arch) {
                info.arch = arch;
                told = true;
            }
            if told {
                asset.info = Some(info);
            }
        }
    }

    /// The other listings they name, which count only once each is seen to name the
    /// project as its own (see `Catalog::elsewhere`).
    pub(crate) fn listings(&self) -> impl Iterator<Item = AppId> + '_ {
        self.listings.iter().filter_map(|id| a_listing(id)).take(LISTINGS_AT_MOST)
    }

    /// What would be left out, for whoever writes the file: a line for each. `key` is
    /// the project's ("owner/name"), where that is known.
    pub fn problems(&self, key: Option<&str>) -> Vec<String> {
        let mut found = Vec::new();
        if self.format == 0 {
            let none = "it doesn't say its format: add \"format\":"; // (not shown)
            found.push(format!("{none} {FORMAT}"));
        }
        if let Some(key) = key.filter(|key| !self.name.is_empty() && !is_its_own_name(&self.name, key)) {
            found.push(format!(
                "the name \"{}\" is not used: it shares no name with the project {key}, and a store can't tell it from somebody else's", // (not shown)
                self.name
            ));
        }
        for path in std::iter::once(&self.icon).filter(|icon| !icon.is_empty()).chain(&self.screenshots) {
            if picture(path).is_none() {
                found.push(format!(
                    "the picture {path} is not used: give the path of a PNG, JPEG or WebP in the project" // (not shown)
                ));
            }
        }
        if self.screenshots.len() > PICTURES_AT_MOST {
            found.push(format!(
                "only the first {PICTURES_AT_MOST} screenshots are shown" // (not shown)
            ));
        }
        for category in self.categories.iter().filter(|key| crate::categories::by_key(key).is_none()) {
            let known: Vec<&str> = crate::categories::ALL.iter().map(|category| category.key).collect();
            found.push(format!(
                "no category \"{category}\"; there are {}", // (not shown)
                known.join(", ")
            ));
        }
        for said in self.controls.iter().filter(|said| !["remote", "gamepad", "touch"].contains(&said.as_str())) {
            found.push(format!(
                "no way to control it called \"{said}\"; there are remote, gamepad and touch" // (not shown)
            ));
        }
        for (kind, url) in &self.links {
            if !LINKS.contains(&kind.as_str()) {
                found.push(format!(
                    "no link called \"{kind}\"; there are {}", // (not shown)
                    LINKS.join(", ")
                ));
            } else if !https(url) {
                found.push(format!(
                    "the link {url} is not used: it needs to start with https://" // (not shown)
                ));
            }
        }
        for (pattern, made_for) in &self.files {
            if !made_for.os.is_empty() && system(&made_for.os).is_none() {
                found.push(format!(
                    "{pattern}: no system \"{}\"; there are linux, windows, macos, android and ios", // (not shown)
                    made_for.os
                ));
            }
            if !made_for.arch.is_empty() && processor(&made_for.arch).is_none() {
                found.push(format!(
                    "{pattern}: no processor \"{}\"; there are x86_64, arm64, x86, armv7, riscv64 and any", // (not shown)
                    made_for.arch
                ));
            }
        }
        for id in self.listings.iter().filter(|id| a_listing(id).is_none()) {
            found.push(format!(
                "the listing {id} is not used: write it as flathub:org.example.App" // (not shown)
            ));
        }
        if self.listings.len() > LISTINGS_AT_MOST {
            found.push(format!(
                "only the first {LISTINGS_AT_MOST} listings are looked at" // (not shown)
            ));
        }
        found
    }
}

/// A listing that can be the project's: not another project, nor anything in a store
/// somebody added, whose entry would name any project it likes.
fn a_listing(id: &str) -> Option<AppId> {
    use crate::model::SourceKind::{FlatpakStore, Own, Repo, Torrent, Web};
    let known =
        |id: &AppId| id.key.split_once('/').is_some_and(|(repo, _)| crate::fdroid::known::by_id(repo).is_some());
    AppId::parse(id)
        .filter(|id| !id.source.is_forge() && ![FlatpakStore, Own, Torrent, Web].contains(&id.source))
        .filter(|id| id.source != Repo || known(id))
}

/// The links a page has a place for.
const LINKS: [&str; 4] = ["bugs", "donate", "source", "help"]; // (not shown)

fn https(url: &str) -> bool {
    url.starts_with("https://") && crate::source::own::valid_address(url)
}

fn one_line(text: &str, at_most: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(at_most).collect()
}

/// Whether a name is the project's to use: it has the project's or its owner's name in
/// it, or they have it in theirs ("Ente Photos" at `ente-io/ente`). Anybody can write
/// "Firefox" in a file, and searches put apps of one name together.
fn is_its_own_name(name: &str, key: &str) -> bool {
    let plain =
        |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let said = plain(name);
    let printable = name.chars().count() <= 60 && !name.chars().any(char::is_control);
    printable
        && said.chars().count() >= 3
        && key.split('/').map(plain).any(|own| own.chars().count() >= 2 && (said.contains(&own) || own.contains(&said)))
}

/// A picture's path in the project: one that stays inside it, of a kind that is drawn.
/// (An address elsewhere would tell that server who looks at the app's page.)
fn picture(path: &str) -> Option<&str> {
    let path = path.trim().trim_start_matches("./");
    let plain = path.chars().all(|c| c.is_ascii_alphanumeric() || "-_./@+ ".contains(c));
    let inside = !path.starts_with('/') && !path.split('/').any(|part| part.is_empty() || part == "..");
    let lower = path.to_ascii_lowercase();
    let drawn = [".png", ".jpg", ".jpeg", ".webp"].iter().any(|ext| lower.ends_with(ext));
    (plain && inside && drawn).then_some(path)
}

/// Whether a file's name is the one meant, `*` standing for any part of it.
fn fits(pattern: &str, name: &str) -> bool {
    let (pattern, name) = (pattern.to_lowercase(), name.to_lowercase());
    let Some((first, rest)) = pattern.split_once('*') else { return pattern == name };
    let Some(mut left) = name.strip_prefix(first) else { return false };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let last = parts.pop().unwrap_or_default();
    for part in parts {
        let Some(at) = left.find(part) else { return false };
        left = &left[at + part.len()..];
    }
    left.ends_with(last)
}

fn system(said: &str) -> Option<Os> {
    Some(match said.to_ascii_lowercase().as_str() {
        "linux" => Os::Linux,
        "windows" => Os::Windows,
        "macos" => Os::MacOs,
        "android" => Os::Android,
        "ios" => Os::Ios,
        _ => return None,
    })
}

fn processor(said: &str) -> Option<TargetArch> {
    Some(TargetArch::One(match said.to_ascii_lowercase().as_str() {
        "x86_64" | "x64" | "amd64" => Arch::X86_64,
        "arm64" | "aarch64" => Arch::Aarch64,
        "x86" | "i686" => Arch::X86,
        "armv7" | "arm32" => Arch::Arm32,
        "riscv64" => Arch::Riscv64,
        "any" => return Some(TargetArch::Any),
        _ => return None,
    }))
}

#[cfg(test)]
mod tests;
