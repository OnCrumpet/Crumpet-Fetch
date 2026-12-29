//! What others made for an app: extensions for VSCodium and Code - OSS from Open VSX, for
//! Blender from its own site, for Kodi from its own list, and for GNOME from its own site.
//! Each has a page of its own here and says which app it is for. (Which apps there are is in
//! [`crate::addons::apps`]; add-ons for games are in [`super::addons`].)
//!
//! May an app that earns money use them? What each says, read on 2026-12-29:
//! * **Open VSX:** "There are no fees associated with publishing or consuming content"
//!   (eclipse.org/legal/open-vsx-registry-faq), nothing against it in the terms of use, and
//!   `robots.txt` lets everybody in, two seconds apart. Whoever asks at a "commercial scale"
//!   is requested to say so first (blogs.eclipse.org/node/8762): it is asked sparingly here.
//! * **Blender:** its terms are for those who publish, who have to license everything under
//!   the GPL or freer. `robots.txt` lets all in but for `/approval-queue/`.
//! * **Kodi:** its rules are for those who publish as well: only free licences, and nothing
//!   paid. `robots.txt` lets all in where the add-ons are. Its trademark policy lets an app
//!   name Kodi to speak of it, not use its logo or look like it. Only Kodi's own list is
//!   read, never another's.
//! * **GNOME:** it has no terms and no `robots.txt`. Its `/about/` says what it is for.
//!
//! Left out: Microsoft's Marketplace, and Visual Studio Code itself (see
//! [`crate::addons::apps::APPS`]).
//!
//! A site is asked in a search only where the app is named in it ("vscodium python") or is
//! on the device: most people have none of these, and their searches are nobody else's
//! business.

mod blender;
mod gnome;
pub mod kodi;
mod openvsx;

use super::addons::{words, GENERIC};
use super::Source;
use crate::addons::apps::{self, App, Extension, File, Key, Site};
use crate::addons::Community;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::dirs::Dirs;
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Beside, Release, SourceKind};
use crate::platform::{FormFactor, Os, Platform};
use std::sync::{Arc, OnceLock};

/// Said where the site has no version of an add-on for this device.
pub const NOT_FOR_THIS_DEVICE: &str = "This add-on has no version for the app on this device.";

/// What a site says of one add-on.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    app: AppSummary,
    /// What the app calls it.
    word: String,
    /// Its newest version for this device. `None` where it has none.
    version: Option<String>,
    prerelease: bool,
    /// The day that version came out.
    published: Option<String>,
    /// Its own words, where the list has them.
    about: Option<String>,
    pictures: Vec<String>,
    file: Option<Fetched>,
    size: Option<u64>,
    app_from: Option<String>,
    app_before: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Fetched {
    url: String,
    name: String,
    sum: Sum,
}

#[derive(Debug, Clone, PartialEq)]
enum Sum {
    Said(String),
    /// In a file of its own beside it.
    At(String),
}

impl Entry {
    fn new(key: &Key, name: &str) -> Entry {
        let mut app = AppSummary::new(key.id(), name.trim());
        app.origin = Some(key.site.label().to_string());
        app.beside = Some(Beside::AddOn);
        app.homepage = key.page();
        Entry {
            app,
            word: key.name.to_string(),
            version: None,
            prerelease: false,
            published: None,
            about: None,
            pictures: Vec::new(),
            file: None,
            size: None,
            app_from: None,
            app_before: None,
        }
    }

    /// As it is shown, for one of the apps it is made for.
    fn shown(mut self, app: &App, platform: &Platform) -> AppSummary {
        self.app.adds_to = Some(app.adds_to(platform));
        self.app.version = self.version;
        self.app.space = self.app.space.or(self.size);
        let texts = [self.app.name.as_str(), self.app.summary.as_str(), self.about.as_deref().unwrap_or_default()];
        self.app.restricted = crate::parental::speaks_of_adult_things(texts);
        self.app
    }
}

pub struct Extensions {
    http: Arc<dyn Http>,
    platform: Platform,
    dirs: Dirs,
    kodi: kodi::List,
    /// GNOME Shell's version as its site counts them ("48", "3.38"), where the person's
    /// session is GNOME's.
    shell: OnceLock<Option<String>>,
}

/// The first of what a site has for an app.
struct Listed {
    all: Vec<Entry>,
    /// All that was asked for it answered.
    whole: bool,
    /// It has more, by its own count.
    more: bool,
}

/// What was typed, as this source reads it.
struct Asked {
    /// The app that is named in it.
    app: Option<&'static App>,
    /// The rest: what an add-on's name has to hold.
    words: Vec<String>,
}

impl Asked {
    fn read(query: &str) -> Asked {
        let typed = words(query);
        let generic = |word: &String| {
            GENERIC.contains(&word.as_str()) || matches!(word.as_str(), "extension" | "extensions")
            // (not shown)
        };
        for app in apps::APPS {
            for name in app.words {
                let name = words(name);
                let Some(at) = typed.windows(name.len()).position(|some| some == name.as_slice()) else { continue };
                let rest: Vec<String> = typed[..at].iter().chain(&typed[at + name.len()..]).cloned().collect();
                // (The app's name and no more asks for the app.)
                if rest.is_empty() || (app.everyday && !rest.iter().any(generic)) {
                    return Asked { app: None, words: Vec::new() };
                }
                return Asked { app: Some(app), words: rest.into_iter().filter(|word| !generic(word)).collect() };
            }
        }
        Asked { app: None, words: typed }
    }

    fn is_in(&self, entry: &Entry) -> bool {
        let name = words(&format!("{} {}", entry.app.name, entry.word)).concat();
        self.words.iter().all(|word| name.contains(word.as_str()))
    }
}

fn nothing_there(key: &str) -> Error {
    Error::NotFound(format!("“{key}” is not an add-on that is known here."))
}

fn some(text: Option<String>) -> Option<String> {
    text.map(|text| text.trim().to_string()).filter(|text| !text.is_empty())
}

fn https(url: &str) -> bool {
    url.starts_with("https://") && !url.contains(char::is_whitespace)
}

impl Extensions {
    pub fn new(http: Arc<dyn Http>, platform: &Platform, dirs: &Dirs) -> Extensions {
        Extensions {
            kodi: kodi::List::kept_in(dirs.cache.join("kodi-addons.xml.gz")),
            http,
            platform: platform.clone(),
            dirs: dirs.clone(),
            shell: OnceLock::new(),
        }
    }

    fn shell(&self) -> Option<&str> {
        let ask = || (self.platform.os == Os::Linux).then(gnome::session_version).flatten();
        self.shell.get_or_init(ask).as_deref()
    }

    /// The app of this site's that is on the device.
    fn here(&self, site: Site) -> Option<&'static App> {
        match site {
            Site::Gnome => self.shell().and_then(|_| apps::of(site).next()),
            _ => apps::of(site).find(|app| !app.here(&self.dirs, self.platform.os).is_empty()),
        }
    }

    /// Which app of this site's an add-on is shown under where nobody named one.
    fn app_of(&self, site: Site) -> &'static App {
        let first = || apps::of(site).next().expect("every site is for an app"); // (not shown)
        self.here(site).unwrap_or_else(first)
    }

    /// Can what this site has be of any use on this system?
    fn has_a_use(&self, site: Site) -> bool {
        site != Site::Gnome || self.platform.os == Os::Linux
    }

    fn list(&self, site: Site, limit: usize) -> Result<Listed> {
        let all = |all: Vec<Entry>| Listed { more: all.len() > limit, whole: true, all };
        match site {
            Site::OpenVsx => openvsx::most_used(self.http.as_ref(), limit),
            Site::Blender => blender::list(self.http.as_ref(), &self.platform).map(all),
            Site::Kodi => self.kodi.read(self.http.as_ref(), &self.platform).map(all),
            Site::Gnome => gnome::most_used(self.http.as_ref(), self.shell(), limit),
        }
    }

    fn search_at(&self, site: Site, asked: &Asked, limit: usize) -> Result<Vec<Entry>> {
        let typed = asked.words.join(" ");
        let mut found = match site {
            _ if asked.words.is_empty() => self.list(site, limit)?.all,
            Site::OpenVsx => openvsx::search(self.http.as_ref(), &typed)?,
            Site::Gnome => gnome::search(self.http.as_ref(), &typed, self.shell())?,
            Site::Blender | Site::Kodi => self.list(site, limit)?.all,
        };
        found.retain(|entry| asked.is_in(entry));
        Ok(found)
    }

    fn one(&self, key: &str, version: Option<&str>) -> Result<(Site, Entry)> {
        let read = Key::read(key).filter(|read| self.has_a_use(read.site)).ok_or_else(|| nothing_there(key))?;
        let http = self.http.as_ref();
        let listed = |all: Vec<Entry>| all.into_iter().find(|entry| entry.app.id.key == key);
        let entry = match read.site {
            Site::OpenVsx => Some(openvsx::one(http, &read, version, &self.platform)?),
            Site::Blender => listed(blender::list(http, &self.platform)?),
            Site::Kodi => listed(self.kodi.read(http, &self.platform)?),
            Site::Gnome => Some(gnome::one(http, &read, self.shell())?),
        };
        Ok((read.site, entry.ok_or_else(|| nothing_there(key))?))
    }
}

impl Source for Extensions {
    fn kind(&self) -> SourceKind {
        SourceKind::Extensions
    }

    /// Where these apps are installed from here.
    fn available_on(&self, platform: &Platform) -> bool {
        matches!(platform.os, Os::Windows | Os::MacOs | Os::Linux) && platform.form_factor != FormFactor::Mobile
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(found, _)| found)
    }

    /// That a site was not heard is no word for the person: they searched for apps.
    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        let asked = Asked::read(query);
        let letters = asked.words.iter().map(|word| word.chars().count()).sum::<usize>();
        let at: Vec<&'static App> = match asked.app {
            Some(app) => vec![app],
            // (Two letters are in hundreds of names, and five words are a question.)
            None if letters < 3 || asked.words.len() > 4 => Vec::new(),
            None => Site::ALL.into_iter().filter_map(|site| self.here(site)).collect(),
        };
        let answers: Vec<(&App, Result<Vec<Entry>>)> = std::thread::scope(|scope| {
            let asked = &asked;
            let asking: Vec<_> = at
                .into_iter()
                .filter(|app| self.has_a_use(app.site))
                .map(|app| (app, scope.spawn(move || self.search_at(app.site, asked, limit))))
                .collect();
            asking.into_iter().filter_map(|(app, one)| Some((app, one.join().ok()?))).collect()
        });
        let heard = answers.iter().all(|(_, answer)| answer.is_ok());
        let lists = answers.into_iter().map(|(app, answer)| {
            let all = answer.unwrap_or_default().into_iter();
            all.map(|entry| entry.shown(app, &self.platform)).collect::<Vec<_>>().into_iter()
        });
        Ok((super::in_turn(lists.collect()).take(limit).collect(), heard))
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::Extension.label())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let (site, entry) = self.one(key, None)?;
        Ok(entry.shown(self.app_of(site), &self.platform))
    }

    /// The newest version alone: the apps keep no older one.
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let (_, entry) = self.one(key, None)?;
        let Some(version) = entry.version.clone() else { return Ok(Vec::new()) };
        let (name, url, digest) = match entry.file {
            Some(file) => {
                let digest = match file.sum {
                    Sum::Said(sum) => Some(format!("sha256:{sum}")), // (not shown)
                    Sum::At(_) => None,
                };
                (file.name, file.url, digest)
            }
            None => (entry.word, entry.app.homepage, None),
        };
        Ok(vec![Release {
            version,
            published: entry.published.unwrap_or_default(),
            prerelease: entry.prerelease,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name,
                size: entry.size.unwrap_or(0),
                url,
                digest,
                info: Some(AssetInfo {
                    format: Format::Extension,
                    os: TargetOs::Unknown,
                    arch: TargetArch::Unknown,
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

    fn about(&self, key: &str) -> Result<Option<String>> {
        match Key::read(key).ok_or_else(|| nothing_there(key))? {
            read if read.site == Site::OpenVsx => openvsx::about(self.http.as_ref(), &read),
            _ => Ok(self.one(key, None)?.1.about),
        }
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        self.one(key, None).map(|(_, entry)| entry.pictures).unwrap_or_default()
    }

    fn add_on_to(&self, key: &str) -> Option<AppSummary> {
        let app = self.app_of(Key::read(key)?.site);
        Some(AppSummary::new(app.id(&self.platform), app.name))
    }

    fn community_add_ons(&self, id: &AppId, limit: usize) -> Result<Community> {
        let Some(app) = apps::app(id).filter(|app| self.has_a_use(app.site)) else {
            return Ok(Community::first_of(Vec::new(), limit));
        };
        let Listed { all, whole, more } = self.list(app.site, limit)?;
        let apps = all.into_iter().take(limit).map(|entry| entry.shown(app, &self.platform)).collect();
        Ok(Community { apps, whole, more })
    }

    fn extension(&self, key: &str, version: Option<&str>) -> Result<Extension> {
        let (site, entry) = self.one(key, version)?;
        let not_here = || Error::Unsupported(NOT_FOR_THIS_DEVICE.to_string());
        let newest = entry.version.ok_or_else(not_here)?;
        if version.is_some_and(|wanted| wanted != newest) {
            return Err(Error::NotFound("That version of this add-on is no longer offered.".to_string()));
        }
        let file = match entry.file {
            None if matches!(site, Site::Kodi | Site::Gnome) => None,
            None => return Err(not_here()),
            Some(file) => {
                let said = match file.sum {
                    Sum::Said(sum) => sum,
                    Sum::At(url) => self.http.get(&url)?,
                };
                let sum = said.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
                if sum.len() != 64 || !sum.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err(Error::Unsupported(
                        "The site doesn't say what this add-on's file should be, so it can't be checked.".to_string(),
                    ));
                }
                Some(File { url: file.url, name: file.name, size: entry.size, sha256: sum })
            }
        };
        Ok(Extension {
            id: entry.app.id,
            site,
            word: entry.word,
            name: entry.app.name,
            version: newest,
            file,
            app_from: entry.app_from,
            app_before: entry.app_before,
        })
    }
}

#[cfg(test)]
mod tests;
