//! Mods for Hollow Knight, from the list that the programs its players install them with use
//! (<https://github.com/hk-modding/modlinks>): the mods in `ModLinks.xml`, and the Modding
//! API, without which the game takes no notice of any, in `ApiLinks.xml`. Each file is on
//! GitHub or a site like it, with its SHA-256 on the list.
//!
//! \[Read on 2026-12-29: the list is under the MIT licence, and calls itself the "information
//! on every public mod that should be accessible via mod installers". It says nothing of
//! programs that earn money, which the licence allows. Its keepers ask that a mod's source be
//! open to read, that it be nothing harmful and that it be for the ages the game is for.\]
//!
//! * `GET raw.githubusercontent.com/hk-modding/modlinks/main/ModLinks.xml`, some 600 kB, kept
//!   as every answer is, and `.../ApiLinks.xml`. Both are asked for when the game's page or a
//!   mod's is opened, or where the game is named in a search. \[Both asked on 2026-12-29.\]

use super::{nothing_there, OneList, NOT_FROM_HERE};
use crate::addons::{games, ForSystem, Package, Place};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary};
use crate::platform::Os;
use crate::told::Told;
use std::collections::HashMap;
use std::sync::Arc;

const MODS: &str = "https://raw.githubusercontent.com/hk-modding/modlinks/main/ModLinks.xml"; // (not shown)
const API: &str = "https://raw.githubusercontent.com/hk-modding/modlinks/main/ApiLinks.xml"; // (not shown)
const PROJECT: &str = "https://github.com/hk-modding/api"; // (not shown)

/// Whose a mod is, in its key: the list says no more than its name, which is the only one of
/// its kind. And the Modding API's own key.
const OF_THE_LIST: &str = "mods"; // (not shown)
const API_KEY: (&str, &str) = ("hk-modding", "api"); // (not shown)

/// One entry (`<Manifest>`) of either list, as text.
struct Entry<'a>(&'a str);

/// A mod's file for one system, or for all.
struct File {
    url: String,
    sha256: String,
}

/// What stands in a tag, as it is meant: out of its `CDATA`, or with the letters XML can't
/// hold put back.
fn plain(text: &str) -> String {
    let text = text.trim();
    match text.strip_prefix("<![CDATA[").and_then(|text| text.strip_suffix("]]>")) {
        Some(inner) => inner.trim().to_string(),
        None => text
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    }
}

/// The list's entries, without what its keepers noted between them.
fn without_notes(xml: &str) -> String {
    let mut parts = xml.split("<!--");
    let first = parts.next().unwrap_or_default().to_string();
    parts.fold(first, |all, part| all + part.split_once("-->").map_or("", |(_, rest)| rest))
}

fn entries(xml: &str) -> impl Iterator<Item = Entry<'_>> {
    xml.split("<Manifest>").skip(1).filter_map(|entry| entry.split_once("</Manifest>")).map(|(entry, _)| Entry(entry))
}

impl<'a> Entry<'a> {
    /// Every `<tag …>` in it: what stands in the tag itself, and what between it and its end.
    fn tags(&self, tag: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
        let mut rest = self.0;
        std::iter::from_fn(move || loop {
            rest = &rest[rest.find(&open)? + open.len()..];
            // (`<Link>` is not `<Links>`.)
            let Some((said, inner)) = rest.split_once('>') else { continue };
            if said.is_empty() || said.starts_with(char::is_whitespace) {
                return Some((said, inner.split_once(&close)?.0));
            }
        })
    }

    fn text(&self, tag: &'a str) -> Option<String> {
        self.tags(tag).next().map(|(_, text)| plain(text)).filter(|text| !text.is_empty())
    }

    fn all(&self, tag: &'a str) -> Vec<String> {
        self.tags(tag).map(|(_, text)| plain(text)).collect()
    }

    fn name(&self) -> String {
        self.text("Name").unwrap_or_default()
    }

    /// Its file by this tag: `Link` for one that is the same everywhere, else a system's.
    /// One without a checksum, or at no `https` address, is none.
    fn file(&self, tag: &'a str) -> Option<File> {
        let (said, url) = self.tags(tag).next()?;
        // (Some have a space before the `=`.)
        let sum = said.split_once("SHA256")?.1.trim_start().strip_prefix('=')?.trim_start().strip_prefix('"')?;
        let sha256 = sum.split('"').next()?.to_ascii_lowercase();
        let url = plain(url);
        let whole = sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit());
        (whole && url.starts_with("https://") && !url.contains(char::is_whitespace)).then_some(File { url, sha256 })
    }

    /// Its file for Windows, and those for the others where they are not the same.
    fn files(&self) -> Option<(File, Vec<ForSystem>)> {
        if let Some(one) = self.file("Link") {
            return Some((one, Vec::new()));
        }
        let others = [(Os::Linux, "Linux"), (Os::MacOs, "Mac")].into_iter().filter_map(|(os, tag)| {
            let File { url, sha256 } = self.file(tag)?;
            Some(ForSystem { os, file_name: file_name(&url), url, sha256: Some(sha256) })
        });
        Some((self.file("Windows")?, others.collect()))
    }

    fn shown(&self) -> Option<AppSummary> {
        let name = self.name();
        let game = games::with(games::Site::ModLinks);
        let id = games::on_the_list(game, OF_THE_LIST, &key_of(&name));
        if !crate::model::valid_key(id.source, &id.key) {
            return None;
        }
        self.files()?;
        let mut app = super::made_for(AppSummary::new(id, &name), game, "ModLinks");
        app.name = self.text("DisplayName").unwrap_or(name);
        app.summary = self.text("Description").unwrap_or_default();
        app.author = self.all("Author").join(", ");
        app.version = self.text("Version");
        app.homepage = self.text("Repository").filter(|url| url.starts_with("https://")).unwrap_or_default();
        app.restricted = crate::parental::speaks_of_adult_things([app.name.as_str(), app.summary.as_str()]);
        Some(app)
    }
}

/// A mod's name as its key has it: "Isma's Embrace" is `Isma-s-Embrace`.
fn key_of(name: &str) -> String {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let parts: Vec<&str> = name.split(|c| !fits(c)).filter(|part| !part.is_empty()).collect();
    parts.join("-").trim_matches(['-', '.']).to_string()
}

fn file_name(url: &str) -> String {
    crate::torrent::percent_decoded(url.rsplit('/').next().unwrap_or_default())
}

/// The mods of the list that can be put in from here. It doesn't say how many people use
/// one: the ones that most others need or are made to go with come first, and what is only
/// there for other mods comes last.
fn read(xml: &str) -> Vec<AppSummary> {
    let xml = without_notes(xml);
    let mut named: HashMap<String, usize> = HashMap::new();
    for name in entries(&xml).flat_map(|entry| [entry.all("Dependency"), entry.all("Integration")].concat()) {
        *named.entry(name).or_default() += 1;
    }
    let mut all: Vec<(bool, usize, AppSummary)> = entries(&xml)
        .filter_map(|entry| {
            let library = entry.all("Tag").iter().any(|tag| tag == "Library"); // (not shown)
            Some((library, named.get(&entry.name()).copied().unwrap_or(0), entry.shown()?))
        })
        .collect();
    all.sort_by_key(|(library, named, _)| (*library, std::cmp::Reverse(*named)));
    all.into_iter().map(|(_, _, app)| app).collect()
}

pub(super) struct HollowKnight {
    http: Arc<dyn Http>,
}

impl HollowKnight {
    pub(super) fn new(http: Arc<dyn Http>) -> HollowKnight {
        HollowKnight { http }
    }

    fn api_id() -> AppId {
        games::on_the_list(games::with(games::Site::ModLinks), API_KEY.0, API_KEY.1)
    }

    /// The Modding API, which has a page of its own as the mods have.
    fn api_shown() -> AppSummary {
        let app = AppSummary::new(HollowKnight::api_id(), "Modding API"); // (not shown)
        let mut app = super::made_for(app, games::with(games::Site::ModLinks), "ModLinks");
        app.author = "HK Modding".to_string(); // (not shown)
        app.summary = "What loads mods in Hollow Knight. Every mod needs it.".to_string();
        app.homepage = PROJECT.to_string();
        app
    }

    fn api(&self) -> Result<Package> {
        let xml = without_notes(&self.http.get(API)?);
        let entry = entries(&xml).next();
        let version = entry.as_ref().and_then(|entry| entry.text("Version"));
        let files = entry.as_ref().and_then(Entry::files);
        let (Some(version), Some((file, others))) = (version, files) else { return Err(cannot()) };
        // Which version of the game it is made for stands in its address and nowhere else:
        // `.../download/1.5.78.11833-77/...`. It is that game's own code, changed: put into
        // another version, it would be the wrong game.
        let of_game = |tag: &str| {
            let game = tag.strip_suffix(version.as_str())?.strip_suffix('-')?;
            let parts = game.split('.').count() >= 3;
            (parts && game.chars().all(|c| c.is_ascii_digit() || c == '.')).then(|| game.to_string())
        };
        let made_for = file.url.split('/').find_map(of_game).ok_or_else(cannot)?;
        Ok(Package {
            id: HollowKnight::api_id(),
            name: "Modding API".to_string(), // (not shown)
            version,
            file_name: file_name(&file.url),
            url: file.url,
            size: None,
            sha256: Some(file.sha256),
            place: Place::HollowKnightApi { made_for },
            needs: Vec::new(),
            others,
        })
    }
}

fn cannot() -> Error {
    Told::new(NOT_FROM_HERE).into()
}

impl OneList for HollowKnight {
    fn all(&self) -> Result<Vec<AppSummary>> {
        let mut all = read(&self.http.get(MODS)?);
        if all.is_empty() {
            return Err(Error::NotFound(MODS.to_string()));
        }
        all.push(HollowKnight::api_shown());
        Ok(all)
    }

    fn known(&self) -> Vec<AppSummary> {
        self.http.kept(MODS).map(|xml| read(&xml)).unwrap_or_default()
    }

    fn version(&self, whose: &str, name: &str) -> Option<String> {
        if (whose, name) == API_KEY {
            return Some(self.api().ok()?.version);
        }
        let id = games::on_the_list(games::with(games::Site::ModLinks), whose, name);
        self.all().ok()?.into_iter().find(|app| app.id == id)?.version
    }

    fn package(&self, id: AppId, whose: &str, name: &str, wanted: Option<&str>) -> Result<Package> {
        let api = self.api()?;
        if (whose, name) == API_KEY {
            super::only_the_newest(wanted, &api.version)?;
            return Ok(api);
        }
        let xml = without_notes(&self.http.get(MODS)?);
        let found = entries(&xml).find(|entry| whose == OF_THE_LIST && key_of(&entry.name()) == name);
        let entry = found.ok_or_else(|| nothing_there(&id))?;
        let (file, others) = entry.files().ok_or_else(cannot)?;
        let version = entry.text("Version").unwrap_or_default();
        super::only_the_newest(wanted, &version)?;
        let game = games::with(games::Site::ModLinks);
        let mut needs = vec![(api.id, api.version)];
        // (Of those the list says no version: it has only the newest of each.)
        let named = entry.all("Dependency").into_iter().filter(|name| !name.is_empty());
        needs.extend(named.map(|name| (games::on_the_list(game, OF_THE_LIST, &key_of(&name)), String::new())));
        Ok(Package {
            id,
            name: entry.text("DisplayName").unwrap_or_else(|| entry.name()),
            version,
            file_name: file_name(&file.url),
            url: file.url,
            size: None,
            sha256: Some(file.sha256),
            place: Place::HollowKnight { folder: entry.name() },
            needs,
            others,
        })
    }

    fn about(&self, _: &str, _: &str) -> Result<Option<String>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cut down from the real lists of 2026-12-29, with an entry that has no checksum.
    const LIST: &str = r#"<?xml version="1.0"?>
<ModLinks xmlns="x"><Manifest>
  <Name>Satchel</Name><Description>For others</Description><Version>0.9.2.0</Version>
  <Link SHA256="AF718EC20F3DA22DA5D1CEB8F3A10C9FF5608C5650D04A4353A846E5E5E976CB"><![CDATA[https://github.com/a/Satchel/releases/download/v1/Satchel.dll]]></Link>
  <Dependencies /><Repository><![CDATA[https://github.com/a/Satchel]]></Repository><Tags><Tag>Library</Tag></Tags>
</Manifest><Manifest>
  <Name>Isma's Embrace</Name><Description>Boss &gt; menu &amp; more</Description>
  <!-- <Version>9.9.9.9</Version> only 1.1 so far -->
  <Version>1.1.0.0</Version>
  <Link SHA256 ="4ab52dd720969566420988bf7c77df48ff63a29dcb46dda7e8e73c536924dc24">
    <![CDATA[https://github.com/a/Isma/releases/download/v1/Isma%20Mod.zip]]></Link>
  <Dependencies><Dependency>Satchel</Dependency><Dependency>Pale Court</Dependency></Dependencies>
  <Repository><![CDATA[https://github.com/a/Isma]]></Repository>
  <Authors><Author>Ann</Author><Author>Bob</Author></Authors>
</Manifest><Manifest>
  <Name>No Sum</Name><Description>x</Description><Version>1</Version><Link><![CDATA[https://github.com/a/b/c.zip]]></Link>
</Manifest><Manifest>
  <Name>Pale Court</Name><DisplayName>The Pale Court</DisplayName><Description>x</Description><Version>1.1.1.7</Version><Links>
    <Linux SHA256="32328da0903cde25173dc4c885b068a1ebc91329506d63be863a24eb35e72945"><![CDATA[https://github.com/P/P/PaleCourt-Lin.zip]]></Linux>
    <Mac SHA256="57b81a833e2eea8c6d63af50144a71d2f2a9fc97423f5ccda4b513ec49f112e0"><![CDATA[https://github.com/P/P/PaleCourt-Mac.zip]]></Mac>
    <Windows SHA256="1646ce8db5b16a49a04b7df13d3b15bbcfd8034809eb8974a2455d6ba1ed1855"><![CDATA[https://github.com/P/P/PaleCourt-Win.zip]]></Windows>
  </Links><Dependencies /></Manifest></ModLinks>"#;

    const API_LIST: &str = r#"<ApiLinks><Manifest><Version>77</Version><Links>
  <Linux SHA256="5d2327d76b2c48e2694e43e90689d867eaa9ac1d9e6fd2998c93087de7b61ddb"><![CDATA[https://github.com/hk-modding/api/releases/download/1.5.78.11833-77/moddingapi.v77.linux.zip]]></Linux>
  <Mac SHA256="6f636af4d831d8892aea984c74d154d558fb23cc0c5b768ab6d7ce4655afac25"><![CDATA[https://github.com/hk-modding/api/releases/download/1.5.78.11833-77/moddingapi.v77.macos.zip]]></Mac>
  <Windows SHA256="bc9f0db3d0916b05cd5a2420bb602fb1b239ce3ff6c289fd84bffb682fb8f1d6"><![CDATA[https://github.com/hk-modding/api/releases/download/1.5.78.11833-77/moddingapi.v77.windows.zip]]></Windows>
  </Links><Files><File>Assembly-CSharp.dll</File></Files></Manifest></ApiLinks>"#;

    struct Lists(&'static str);
    impl Http for Lists {
        fn get(&self, url: &str) -> Result<String> {
            match url {
                MODS => Ok(LIST.to_string()),
                API => Ok(self.0.to_string()),
                _ => panic!("{url}"),
            }
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(Error::Cancelled)
        }
    }

    fn package(api: &'static str, whose: &str, name: &str) -> Result<Package> {
        let id = games::on_the_list(games::with(games::Site::ModLinks), whose, name);
        HollowKnight::new(Arc::new(Lists(api))).package(id, whose, name, None)
    }

    #[test]
    fn the_list_is_read_with_what_others_go_with_first_and_libraries_last() {
        let all = HollowKnight::new(Arc::new(Lists(API_LIST))).all().unwrap();
        let told: Vec<_> = all.iter().map(|app| (app.name.as_str(), app.version.as_deref())).collect();
        assert_eq!(
            told,
            [
                ("The Pale Court", Some("1.1.1.7")),
                ("Isma's Embrace", Some("1.1.0.0")),
                ("Satchel", Some("0.9.2.0")),
                ("Modding API", None) // (not shown)
            ]
        );
        let isma = &all[1];
        assert_eq!(isma.id.to_string(), "addon:modlinks/hollow-knight/mods/Isma-s-Embrace");
        assert_eq!((isma.summary.as_str(), isma.author.as_str()), ("Boss > menu & more", "Ann, Bob"));
        assert_eq!(isma.homepage, "https://github.com/a/Isma");
        assert!(all.iter().all(|app| crate::model::valid_key(app.id.source, &app.id.key)));
    }

    #[test]
    fn a_mod_says_its_checksum_what_it_needs_and_its_file_on_each_system() {
        let isma = package(API_LIST, "mods", "Isma-s-Embrace").unwrap();
        assert_eq!(isma.place, Place::HollowKnight { folder: "Isma's Embrace".into() });
        assert_eq!(isma.file_name, "Isma Mod.zip");
        assert_eq!(isma.sha256.as_deref(), Some("4ab52dd720969566420988bf7c77df48ff63a29dcb46dda7e8e73c536924dc24"));
        let needs: Vec<_> = isma.needs.iter().map(|(id, v)| (id.key.as_str(), v.as_str())).collect();
        assert_eq!(
            needs,
            [
                ("modlinks/hollow-knight/hk-modding/api", "77"),
                ("modlinks/hollow-knight/mods/Satchel", ""),
                ("modlinks/hollow-knight/mods/Pale-Court", "")
            ]
        );
        let court = package(API_LIST, "mods", "Pale-Court").unwrap();
        assert_eq!(court.on(Os::Windows).file_name, "PaleCourt-Win.zip");
        let linux = court.on(Os::Linux);
        assert_eq!(linux.url, "https://github.com/P/P/PaleCourt-Lin.zip");
        assert!(linux.sha256.unwrap().starts_with("32328da0"));
        assert!(court.on(Os::MacOs).sha256.unwrap().starts_with("57b81a83"));
        assert_eq!(isma.on(Os::Linux), isma);
        for unknown in [("mods", "No-Such"), ("ann", "Satchel")] {
            assert!(matches!(package(API_LIST, unknown.0, unknown.1), Err(Error::NotFound(_))), "{unknown:?}");
        }
        assert_eq!(package(API_LIST, "mods", "No-Sum").unwrap_err().told("").summary, NOT_FROM_HERE);
    }

    #[test]
    fn the_modding_api_says_which_version_of_the_game_it_is_made_for() {
        let api = package(API_LIST, "hk-modding", "api").unwrap();
        assert_eq!(api.place, Place::HollowKnightApi { made_for: "1.5.78.11833".into() });
        assert_eq!((api.version.as_str(), api.needs.len(), api.others.len()), ("77", 0, 2));
        // An address that doesn't say it: nothing is put in on a guess.
        let unsaid: &'static str = Box::leak(API_LIST.replace("1.5.78.11833-77", "v77").into_boxed_str());
        assert_eq!(package(unsaid, "hk-modding", "api").unwrap_err().told("").summary, NOT_FROM_HERE);
    }
}
