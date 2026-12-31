//! Fonts under open licences, from Fontsource's registry: Google's and other
//! collections in one list, each font with its maker, its licence and the files as the
//! maker made them. <https://fontsource.org/docs/api/registry>
//!
//! A font is not a program. Its files go among the person's own fonts, where every app
//! finds them, with its licence beside them; nothing of it is run. (The files a website
//! would use, cut up by alphabet, are of no use to a desktop: the registry has the whole
//! ones.) Only fonts whose licence lets anyone use them for anything are listed.

use super::kept_list::{best, KeptList, Part};
use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Os, Platform};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const API: &str = "https://api.fontsource.org"; // (not shown)

/// The licences a font here is under, by their short names (SPDX's): each lets it be
/// used for anything, sold work included. One under any other is not listed.
const LICENCES: [&str; 9] =
    ["OFL-1.1", "OFL-1.0", "Apache-2.0", "MIT", "Ubuntu-font-1.0", "UFL-1.0", "CC0-1.0", "Unlicense", "BSD-3-Clause"]; // (not shown)

/// What is kept of a font.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    id: String,
    name: String,
    designer: String,
    license: String,
    /// "sans-serif", "monospace".
    kind: String,
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct Family {
    id: String,
    family: String,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    #[serde(default)]
    status: String,
    #[serde(default)]
    classifications: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    designer: Option<String>,
    license: Option<Licence>,
}

#[derive(Deserialize)]
struct Licence {
    #[serde(default)]
    id: String,
    #[serde(default)]
    text: String,
}

fn read(_: &str, fetched: &Path) -> Result<Vec<Entry>> {
    #[derive(Deserialize)]
    struct Families(#[serde(deserialize_with = "super::each")] Vec<Family>);
    let Families(families) = serde_json::from_reader(std::io::BufReader::new(std::fs::File::open(fetched)?))?;
    let kept = families.into_iter().filter_map(|font| {
        let license = font.license.map(|licence| licence.id).unwrap_or_default();
        // (One that was replaced by another is had by the other's name.)
        let offered = font.status != "deprecated" && LICENCES.contains(&license.as_str()); // (not shown)
        (offered && crate::model::valid_key(SourceKind::Fonts, &font.id)).then(|| Entry {
            name: font.display_name.filter(|name| !name.trim().is_empty()).unwrap_or(font.family),
            designer: font.designer.unwrap_or_default(),
            kind: font.classifications.into_iter().next().unwrap_or_default(),
            tags: font.tags.iter().filter_map(|tag| tag.rsplit('/').next()).map(str::to_string).collect(),
            id: font.id,
            license,
        })
    });
    Ok(kept.collect())
}

/// One file of a font.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

/// A font's files as its maker made them, and its licence in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub family: String,
    pub version: String,
    pub licence: String,
    pub files: Vec<File>,
}

#[derive(Deserialize)]
struct Sources {
    #[serde(default)]
    family: String,
    license: Option<Licence>,
    #[serde(deserialize_with = "super::each")]
    sources: Vec<SourceFile>,
}

#[derive(Deserialize)]
struct SourceFile {
    sha256: String,
    filename: String,
    #[serde(default)]
    size: u64,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(rename = "fontVersion")]
    version: Option<serde_json::Value>,
}

/// The number in what a font file says of its version: "Version 4.001;git-66647c0bb" is
/// 4.001. As it stands where there is none.
fn number_in(text: &str) -> String {
    let text = text.trim();
    let digit = |c: char| c.is_ascii_digit();
    let number: String = text.chars().skip_while(|c| !digit(*c)).take_while(|c| digit(*c) || *c == '.').collect();
    match number.trim_end_matches('.') {
        "" => text.to_string(),
        number => number.to_string(),
    }
}

/// Read what the registry says of one font's files. Of a font that comes both as one
/// file for every weight and as a file for each, the latter: every program can use it.
/// Each file goes by the SHA-256 it must add up to, which is also where it is.
pub fn files_in(answer: &str) -> Result<Files> {
    let said: Sources = serde_json::from_str(answer)?;
    let version = said.sources.iter().find_map(|file| match file.version.as_ref()? {
        serde_json::Value::String(text) => Some(number_in(text)),
        serde_json::Value::Number(number) => Some(number.to_string()),
        _ => None,
    });
    let any_static = said.sources.iter().any(|file| file.kind == "static"); // (not shown)
    let mut files: Vec<File> = Vec::new();
    for file in said.sources.iter().filter(|file| !any_static || file.kind == "static") {
        let whole = file.sha256.len() == 64 && file.sha256.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
        let name = crate::plan::safe_file_name(&file.filename);
        let is_font = [".ttf", ".otf"].iter().any(|ending| name.to_lowercase().ends_with(ending));
        if whole && is_font && !files.iter().any(|other| other.name.eq_ignore_ascii_case(&name)) {
            files.push(File {
                url: format!("{API}/v1/registry/sources/{}/download", file.sha256), // (not shown)
                sha256: file.sha256.clone(),
                size: file.size,
                name,
            });
        }
    }
    if files.is_empty() {
        return Err(Error::NotFound("the font has no files that can be installed".to_string()));
        // (not shown)
    }
    Ok(Files {
        family: said.family,
        version: version.unwrap_or_else(|| "latest".to_string()),
        licence: said.license.map(|licence| licence.text).unwrap_or_default(),
        files,
    })
}

/// Where the registry says what a font's files are.
pub fn files_at(id: &str) -> String {
    format!("{API}/v1/registry/families/{id}/sources") // (not shown)
}

impl Entry {
    fn about(&self) -> &'static str {
        match self.kind.as_str() {
            "serif" => "A serif font",
            "sans-serif" => "A sans-serif font",
            "slab-serif" => "A slab serif font",
            "handwriting" => "A handwriting font",
            "monospace" => "A font with letters of one width, for code",
            "symbols" => "A font of symbols",
            "display" => "A font for headings",
            _ => "A font",
        }
    }

    fn summary(&self) -> AppSummary {
        let id = AppId::new(SourceKind::Fonts, self.id.clone());
        let page = crate::model::source_page(&id, "").unwrap_or_default();
        let mut app = AppSummary::new(id, self.name.clone());
        app.summary = self.about().to_string();
        app.author = self.designer.clone();
        app.license = Some(self.license.clone());
        app.homepage = page;
        app
    }
}

pub struct Fonts {
    http: Arc<dyn Http>,
    list: KeptList<Entry>,
    os: Os,
}

impl Fonts {
    pub fn new(http: Arc<dyn Http>, dir: PathBuf, os: Os) -> Fonts {
        let part = Part { name: "fonts", url: format!("{API}/v1/registry/families") }; // (not shown)
        Fonts { list: KeptList::new(http.clone(), dir, vec![part], read), http, os }
    }

    fn entry(&self, key: &str) -> Result<Entry> {
        let all = self.list.all()?;
        all.iter()
            .find(|entry| entry.id == key)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("Fontsource has no font called \"{key}\".")))
    }
}

/// What was typed, without the word for what these all are: "inter font" asks for Inter,
/// and "font" alone for none in particular. `None` where the word was not there.
fn without_font(query: &str) -> (String, bool) {
    let word = |w: &&str| !matches!(w.to_lowercase().as_str(), "font" | "fonts" | "typeface" | "typefaces");
    let words: Vec<&str> = query.split_whitespace().collect();
    let left: Vec<&str> = words.iter().copied().filter(|w| word(w)).collect();
    (left.join(" "), left.len() < words.len())
}

impl Source for Fonts {
    fn kind(&self) -> SourceKind {
        SourceKind::Fonts
    }

    /// Where a person can have fonts of their own: the three desktops.
    fn available_on(&self, platform: &Platform) -> bool {
        let touch = platform.linux.as_ref().is_some_and(|linux| linux.ubuntu_touch);
        matches!(platform.os, Os::Linux | Os::Windows | Os::MacOs) && !touch
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    /// Fonts have the names of everything there is ("Signal", "Notable", "Inter"): one is
    /// found by its whole name, and by a part of it only where a font was asked for.
    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        let Some(all) = self.list.at_hand() else { return Ok((Vec::new(), false)) };
        let (words, asked) = without_font(query);
        let whole = |entry: &&Entry| asked || super::searched(&entry.name) == super::searched(words.trim());
        let hits = best(&all, &words, usize::MAX, |entry| (&entry.name, &entry.id, "", 0));
        let hits: Vec<AppSummary> = hits.into_iter().filter(whole).take(limit).map(Entry::summary).collect();
        Ok((hits, self.list.is_whole()))
    }

    fn warm_up(&self) {
        let _ = self.list.all();
    }

    fn ready(&self) -> bool {
        self.list.is_read()
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::Font.label())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        self.entry(key).map(|entry| entry.summary())
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.entry(key).map(|entry| entry.tags).unwrap_or_default()
    }

    /// Other fonts of the same kind and feeling.
    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        let (Some(all), Ok(this)) = (self.list.at_hand(), self.entry(key)) else { return Vec::new() };
        let shared = |other: &Entry| other.tags.iter().filter(|tag| this.tags.contains(tag)).count();
        let mut near: Vec<&Entry> =
            all.iter().filter(|other| other.id != this.id && other.kind == this.kind && shared(other) > 0).collect();
        near.sort_by_key(|other| std::cmp::Reverse(shared(other)));
        near.into_iter().take(limit).map(Entry::summary).collect()
    }

    fn versions(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|key| Some((key.clone(), super::hosts::newest(&self.releases(key).ok()?)?))).collect()
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let entry = self.entry(key)?;
        let url = files_at(&entry.id);
        let files = files_in(&self.http.get(&url)?)?;
        Ok(vec![Release {
            version: files.version,
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: entry.name,
                size: files.files.iter().map(|file| file.size).sum(),
                url,
                digest: None,
                info: Some(AssetInfo {
                    format: Format::Font,
                    // (The same files on every desktop.)
                    os: TargetOs::Known(self.os),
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
}

#[cfg(test)]
mod tests;
