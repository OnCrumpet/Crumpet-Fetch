//! What Luanti (Minetest until 2024) is played with, from its own site, ContentDB
//! (<https://content.luanti.org>): games, mods and texture packs. Luanti alone is only what
//! runs them.
//!
//! \[Read on 2026-12-29: ContentDB's terms (`app/flatpages/terms.md` of
//! <https://github.com/luanti-org/contentdb>) say what may be published there, and nothing
//! against other programs or ones that earn money. Its description of how Luanti asks it is
//! "useful \[...\] for implementing your own client for ContentDB to install mods"
//! (`docs/luanti_client.md`). `robots.txt` shuts out two makers of language models by name.
//! Each package names its licence on its page: some may not be used to earn money, which is
//! for whoever plays them, since each is fetched from there and not handed on.\]
//!
//! \[Written from that description and ContentDB's own code, and tried on made-up answers
//! alone: the site itself was not asked. A browser's visit to it is met by a check
//! against bots, which is not gone around: an answer that is no list is an error here.\]
//!
//! * `GET content.luanti.org/api/packages/?type=mod&type=game&type=txp&hide=desktop_default`:
//!   everything that is not given up, the best first, as Luanti itself asks. Then the names
//!   of those that have no warning about what is in them. Both are kept as every answer is,
//!   and asked for when Luanti's page or a package's is opened, or where a search names it.
//! * `GET .../api/packages/<author>/<name>/` for its description, `.../releases/` for a
//!   file's size and SHA-256, and `.../dependencies/?only_hard=1` for what a mod needs.

use super::{nothing_there, OneList, NOT_FROM_HERE};
use crate::addons::{games, Luanti as Kind, Package, Place};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{AppId, AppSummary};

use crate::told::Told;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

const SITE: &str = "https://content.luanti.org"; // (not shown)
const LIST: &str = "https://content.luanti.org/api/packages/?type=mod&type=game&type=txp&hide=desktop_default"; // (not shown)
/// Those without a warning about blood, swearing, gambling and the like.
const FOR_ALL: &str =
    "https://content.luanti.org/api/packages/?type=mod&type=game&type=txp&hide=android_default&fmt=keys"; // (not shown)

/// A package on the list.
#[derive(Deserialize)]
struct Entry {
    author: String,
    name: String,
    title: String,
    #[serde(default)]
    short_description: String,
    #[serde(rename = "type")]
    kind: String,
    /// The newest one's number: it grows with each, and is what Luanti goes by.
    #[serde(default)]
    release: Option<u64>,
    #[serde(default)]
    thumbnail: Option<String>,
}

#[derive(Deserialize)]
struct Named {
    author: String,
    name: String,
}

#[derive(Deserialize)]
struct Release {
    id: u64,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    min_minetest_version: Option<Version>,
    #[serde(default)]
    max_minetest_version: Option<Version>,
}

#[derive(Deserialize)]
struct Version {
    name: String,
}

/// A mod that another needs, by its name in the game, and the packages it is in.
#[derive(Deserialize)]
struct Need {
    name: String,
    #[serde(default)]
    is_optional: bool,
    #[serde(default)]
    packages: Vec<String>,
}

/// What a mod needs, sorted by where it comes from.
#[derive(Default)]
struct Needs {
    mods: Vec<AppId>,
    /// These come with some games, and are not to be had alone.
    with_games: Vec<(String, String)>,
    nowhere: Vec<String>,
}

/// An author's name as a key has it. (Some have a space in theirs.)
fn key_of(author: &str) -> String {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    author.chars().map(|c| if fits(c) { c } else { '-' }).collect()
}

impl Entry {
    fn kind(&self) -> Option<Kind> {
        Some(match self.kind.as_str() {
            "game" => Kind::Game,   // (not shown)
            "mod" => Kind::Mod,     // (not shown)
            "txp" => Kind::Texture, // (not shown)
            _ => return None,
        })
    }

    fn id(&self) -> AppId {
        games::on_the_list(games::with(games::Site::ContentDb), &key_of(&self.author), &self.name)
    }

    fn whole_name(&self) -> String {
        format!("{}/{}", self.author, self.name)
    }

    /// Its address, below the site's or the site's for programs.
    fn at(&self, below: &str) -> String {
        format!("{SITE}{below}/packages/{}/{}/", url_encode(&self.author), url_encode(&self.name))
    }

    /// Can it be put in from here? (Luanti as well drops what is not named so.)
    fn is_good(&self) -> bool {
        let named = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        let id = self.id();
        self.release.is_some()
            && self.kind().is_some()
            && !self.name.is_empty()
            && self.name.chars().all(named)
            && crate::model::valid_key(id.source, &id.key)
    }

    fn shown(&self, for_all: bool) -> AppSummary {
        let app = AppSummary::new(self.id(), &self.title);
        let mut app = super::made_for(app, games::with(games::Site::ContentDb), "ContentDB");
        // (Three kinds of thing are in one list.)
        let kind = match self.kind() {
            Some(Kind::Game) => "Game",
            Some(Kind::Texture) => "Texture pack",
            _ => "Mod",
        };
        app.summary = format!("{kind}: {}", self.short_description);
        app.author = self.author.clone();
        app.version = self.release.map(|release| release.to_string());
        app.homepage = self.at("");
        app.icon_url = self.thumbnail.clone().filter(|url| url.starts_with(SITE));
        app.restricted =
            !for_all || crate::parental::speaks_of_adult_things([self.title.as_str(), self.short_description.as_str()]);
        app
    }
}

/// The list, as it is shown. Without the names of those that are for everybody, none is
/// taken for one.
fn read(list: &str, for_all: Option<&str>) -> Result<Vec<AppSummary>> {
    let named: Vec<Named> = for_all.map(serde_json::from_str).transpose()?.unwrap_or_default();
    let for_all: HashSet<String> = named.into_iter().map(|one| format!("{}/{}", one.author, one.name)).collect();
    let all = entries(list)?;
    Ok(all.iter().map(|entry| entry.shown(for_all.contains(&entry.whole_name()))).collect())
}

fn entries(list: &str) -> Result<Vec<Entry>> {
    // (One that is written in a way not known here doesn't take the others with it.)
    let all: Vec<serde_json::Value> = serde_json::from_str(list)?;
    let all = all.into_iter().filter_map(|one| serde_json::from_value::<Entry>(one).ok());
    Ok(told_apart(all.filter(Entry::is_good).collect()))
}

/// Without those whose author's name had to be changed for the key, where another has that
/// key: "A B" and "A-B" are two people, and one id is one add-on.
fn told_apart(mut all: Vec<Entry>) -> Vec<Entry> {
    let mut having: HashMap<AppId, usize> = HashMap::new();
    for entry in &all {
        *having.entry(entry.id()).or_default() += 1;
    }
    all.retain(|entry| key_of(&entry.author) == entry.author || having[&entry.id()] == 1);
    all
}

pub(super) struct Luanti {
    http: Arc<dyn Http>,
}

impl Luanti {
    pub(super) fn new(http: Arc<dyn Http>) -> Luanti {
        Luanti { http }
    }

    fn entries(&self) -> Result<Vec<Entry>> {
        entries(&self.http.get(LIST)?)
    }

    fn newest(&self, entry: &Entry) -> Result<Option<Release>> {
        let all: Vec<Release> = serde_json::from_str(&self.http.get(&format!("{}releases/", entry.at("/api")))?)?; // (not shown)
        Ok(all.into_iter().find(|release| Some(release.id) == entry.release))
    }

    /// What a mod can't do without, as Luanti chooses it: the mod of just that name, else
    /// one that comes with some game, else the best that has it among others.
    fn needs(&self, entry: &Entry, all: &[Entry]) -> Result<Needs> {
        let mut needs = Needs::default();
        if entry.kind() != Some(Kind::Mod) {
            return Ok(needs);
        }
        let answer = self.http.get(&format!("{}dependencies/?only_hard=1", entry.at("/api")))?;
        let mut said: BTreeMap<String, Vec<Need>> = serde_json::from_str(&answer)?;
        let its = said.remove(&entry.whole_name()).unwrap_or_default();
        for need in its.into_iter().filter(|need| !need.is_optional) {
            let having: Vec<&Entry> = all.iter().filter(|one| need.packages.contains(&one.whole_name())).collect();
            let of = |kind: Kind| having.iter().find(move |one| one.kind() == Some(kind));
            let exactly = having.iter().find(|one| one.kind() == Some(Kind::Mod) && one.name == need.name);
            if let Some(one) = exactly {
                needs.mods.push(one.id());
            } else if let Some(game) = of(Kind::Game) {
                needs.with_games.push((need.name, game.title.clone()));
            } else if let Some(one) = of(Kind::Mod) {
                needs.mods.push(one.id());
            } else {
                needs.nowhere.push(need.name);
            }
        }
        needs.mods.dedup();
        Ok(needs)
    }
}

impl OneList for Luanti {
    fn all(&self) -> Result<Vec<AppSummary>> {
        read(&self.http.get(LIST)?, Some(&self.http.get(FOR_ALL)?))
    }

    fn known(&self) -> Vec<AppSummary> {
        let Some(list) = self.http.kept(LIST) else { return Vec::new() };
        read(&list, self.http.kept(FOR_ALL).as_deref()).unwrap_or_default()
    }

    fn version(&self, whose: &str, name: &str) -> Option<String> {
        let all = self.entries().ok()?;
        all.iter().find(|one| key_of(&one.author) == whose && one.name == name)?.release.map(|one| one.to_string())
    }

    fn package(&self, id: AppId, _: &str, _: &str, wanted: Option<&str>) -> Result<Package> {
        let all = self.entries()?;
        let entry = all.iter().find(|one| one.id() == id).ok_or_else(|| nothing_there(&id))?;
        let kind = entry.kind().ok_or_else(|| nothing_there(&id))?;
        let release = self.newest(entry)?.ok_or_else(|| Error::from(Told::new(NOT_FROM_HERE)))?;
        let version = release.id.to_string();
        super::only_the_newest(wanted, &version)?;
        let needs = self.needs(entry, &all)?;
        if !needs.nowhere.is_empty() {
            let names = needs.nowhere.join(", ");
            return Err(Told::new(NOT_FROM_HERE)
                .detail(format!("It needs other mods that ContentDB doesn't have: {names}."))
                .into());
        }
        Ok(Package {
            id,
            name: entry.title.clone(),
            url: format!("{}releases/{version}/download/", entry.at("")), // (not shown)
            version,
            file_name: format!("{}.zip", entry.name),
            size: Some(release.size).filter(|size| *size > 0),
            sha256: release.sha256,
            place: Place::Luanti { kind, folder: entry.name.clone() },
            // (A mod says no version of what it needs.)
            needs: needs.mods.into_iter().map(|id| (id, String::new())).collect(),
            others: Vec::new(),
        })
    }

    /// Its description, after what it can't be played without: that is told nowhere else.
    fn about(&self, whose: &str, name: &str) -> Result<Option<String>> {
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            long_description: Option<String>,
        }
        let all = self.entries()?;
        let Some(entry) = all.iter().find(|one| key_of(&one.author) == whose && one.name == name) else {
            return Ok(None);
        };
        let page: Page = serde_json::from_str(&self.http.get(&entry.at("/api"))?)?;
        let mut parts: Vec<String> = Vec::new();
        if let Some(release) = self.newest(entry)? {
            parts.extend(release.min_minetest_version.map(|least| format!("It needs Luanti {} or newer.", least.name)));
            parts.extend(
                release
                    .max_minetest_version
                    .map(|most| format!("It is not for versions of Luanti after {}.", most.name)),
            );
        }
        for (part, game) in self.needs(entry, &all)?.with_games {
            parts.push(format!("It is for games that have the mod “{part}” in them, such as {game}."));
        }
        parts.extend(page.long_description.filter(|text| !text.trim().is_empty()));
        Ok(Some(parts.join("\n\n")).filter(|text| !text.is_empty()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written after `as_short_dict` in ContentDB's `app/models/packages.py`.
    const PACKAGES: &str = r#"[
        {"author":"Ann B","name":"nodes","release":31,"short_description":"Dig","thumbnail":"https://content.luanti.org/thumbnails/1/a.jpg","title":"Nodes","type":"game"},
        {"author":"bob","name":"all_mobs","release":30,"short_description":"Many","thumbnail":null,"title":"All mobs","type":"mod"},
        {"author":"bob","name":"mobs","release":29,"short_description":"Blood","thumbnail":"https://elsewhere.example/a.jpg","title":"Mobs","type":"mod"},
        {"author":"eve","name":"wolves","release":28,"short_description":"x","thumbnail":null,"title":"Wolves","type":"mod"},
        {"author":"eve","name":"lost","release":27,"short_description":"x","thumbnail":null,"title":"Lost","type":"mod"},
        {"author":"eve","name":"paint","release":26,"short_description":"x","thumbnail":null,"title":"Paint","type":"txp"},
        {"author":"eve","name":"../up","release":25,"short_description":"x","thumbnail":null,"title":"Up","type":"mod"},
        {"author":"eve","name":"never_out","release":null,"short_description":"x","thumbnail":null,"title":"None","type":"mod"},
        {"author":"eve","name":"new_kind","release":1,"title":"New","type":"shader"},
        {"odd":1}]"#;

    struct ContentDb(&'static str);
    impl Http for ContentDb {
        fn get(&self, url: &str) -> Result<String> {
            let path = url.strip_prefix("https://content.luanti.org/api/packages/").unwrap_or_else(|| panic!("{url}"));
            Ok(match path {
                "?type=mod&type=game&type=txp&hide=desktop_default" => self.0,
                "?type=mod&type=game&type=txp&hide=android_default&fmt=keys" => {
                    r#"[{"author":"Ann B","name":"nodes","type":"game"},{"author":"eve","name":"wolves","type":"mod"}]"#
                }
                "eve/wolves/releases/" => {
                    r#"[{"id":28,"url":"https://content.luanti.org/uploads/a.zip","size":12,"sha256":"ab","min_minetest_version":{"name":"5.9","protocol_version":44,"is_dev":false},"max_minetest_version":null},{"id":20,"size":3,"sha256":null}]"#
                }
                "Ann%20B/nodes/releases/" => r#"[{"id":31,"size":0,"sha256":null}]"#,
                "eve/lost/releases/" => r#"[{"id":27}]"#,
                // (With what those need as well, and one that would only be nice to have.)
                "eve/wolves/dependencies/?only_hard=1" => {
                    r#"{"bob/mobs":[{"name":"x","is_optional":false,"packages":[]}],"eve/wolves":[
                        {"name":"mobs","is_optional":false,"packages":["bob/all_mobs","Ann B/nodes","bob/mobs"]},
                        {"name":"default","is_optional":false,"packages":["bob/all_mobs","Ann B/nodes"]},
                        {"name":"sky","is_optional":false,"packages":["bob/all_mobs"]},
                        {"name":"nice","is_optional":true,"packages":[]}]}"#
                }
                "eve/lost/dependencies/?only_hard=1" => {
                    r#"{"eve/lost":[{"name":"gone","is_optional":false,"packages":["bob/deleted"]}]}"#
                }
                "eve/wolves/" => r##"{"long_description":"# Howl","author":"eve"}"##,
                _ => panic!("{url}"),
            }
            .to_string())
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

    fn package(whose: &str, name: &str) -> Result<Package> {
        let id = games::on_the_list(games::with(games::Site::ContentDb), whose, name);
        Luanti::new(Arc::new(ContentDb(PACKAGES))).package(id, whose, name, None)
    }

    #[test]
    fn what_can_be_put_in_is_listed_and_what_has_a_warning_is_not_for_everybody() {
        let all = Luanti::new(Arc::new(ContentDb(PACKAGES))).all().unwrap();
        let names: Vec<_> = all.iter().map(|app| app.name.as_str()).collect();
        assert_eq!(names, ["Nodes", "All mobs", "Mobs", "Wolves", "Lost", "Paint"]);
        assert_eq!(all[0].id.key, "contentdb/luanti/Ann-B/nodes");
        assert_eq!((all[0].summary.as_str(), all[5].summary.as_str()), ("Game: Dig", "Texture pack: x"));
        assert_eq!(all[0].homepage, "https://content.luanti.org/packages/Ann%20B/nodes/");
        assert!(all[0].icon_url.is_some() && all[2].icon_url.is_none(), "a picture from elsewhere");
        assert!(!all[0].restricted && all[2].restricted);
        // Not the list but a page: nothing is taken for one.
        assert!(Luanti::new(Arc::new(ContentDb("<html>Making sure you're not a bot</html>"))).all().is_err());
    }

    #[test]
    fn two_authors_with_one_key_are_not_taken_for_one() {
        let names = |authors: &[&str]| -> Vec<String> {
            let all = authors.iter().map(|author| {
                serde_json::json!({"author":author,"name":"nodes","release":1,"title":format!("By {author}"),"type":"mod"})
            });
            let list = serde_json::Value::from_iter(all).to_string();
            entries(&list).unwrap().into_iter().map(|entry| entry.title).collect()
        };
        assert_eq!(names(&["A B", "A-B", "C D"]), ["By A-B", "By C D"]);
        assert_eq!(names(&["A B", "A+B"]), Vec::<String>::new(), "nobody can say whose it is");
    }

    #[test]
    fn a_mod_needs_the_mod_of_that_name_and_not_what_comes_with_games() {
        let wolves = package("eve", "wolves").unwrap();
        let needs: Vec<_> = wolves.needs.iter().map(|(id, version)| (id.key.as_str(), version.as_str())).collect();
        assert_eq!(needs, [("contentdb/luanti/bob/mobs", ""), ("contentdb/luanti/bob/all_mobs", "")]);
        assert_eq!(wolves.url, "https://content.luanti.org/packages/eve/wolves/releases/28/download/");
        assert_eq!((wolves.version.as_str(), wolves.size, wolves.sha256.as_deref()), ("28", Some(12), Some("ab")));
        assert_eq!(wolves.place, Place::Luanti { kind: Kind::Mod, folder: "wolves".into() });

        let nodes = package("Ann-B", "nodes").unwrap();
        assert_eq!((nodes.size, nodes.needs.len()), (None, 0));
        assert_eq!(nodes.url, "https://content.luanti.org/packages/Ann%20B/nodes/releases/31/download/");
        let lost = package("eve", "lost").unwrap_err().told("");
        assert!(lost.summary == NOT_FROM_HERE && lost.detail.contains("gone"), "{lost:?}");

        let about = Luanti::new(Arc::new(ContentDb(PACKAGES))).about("eve", "wolves").unwrap().unwrap();
        let said = ["It needs Luanti 5.9 or newer.", "have the mod “default” in them, such as Nodes.", "# Howl"];
        assert!(said.iter().all(|part| about.contains(part)), "{about}");
    }
}
