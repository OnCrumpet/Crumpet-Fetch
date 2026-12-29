//! Mods for Balatro, from the Balatro Mod Index
//! (<https://github.com/skyline69/balatro-mod-index>): a folder for each, saying what it is,
//! what it needs and where its file is.
//!
//! \[Read on 2026-12-29: the index is under the MIT licence, and says that whoever puts a mod
//! on it agrees to its being shown and handed on by the program it was made for. Nothing in
//! it speaks of other programs, or of ones that earn money: the licence allows both. The mods
//! are fetched from their makers' own projects on GitHub, as the index links them.\]
//!
//! **The index is no longer looked after:** its ReadMe has said so since 2026-09-29. So no new
//! mods come to it, and none is taken off it. Its list comes with Crumpet Fetch
//! (`data/balatro-mods.json`, made by `scripts/balatro-mods.py`): to fetch it is some 140 MB,
//! nearly all pictures, for a list that changes no more. Nobody is asked anything for a list
//! or a search, but GitHub for the pictures of the mods that are shown. A mod's page asks GitHub for its newest version, outside the API whose sixty
//! requests an hour are few:
//! * `GET github.com/<project>/releases/latest`, for where it leads: the newest release.
//! * `GET github.com/<project>/commits/<branch>.atom`, for a mod whose file is a branch as it
//!   is now: its last change, whose day is the version here.
//!
//! \[Neither of the two could be asked from where this was written, on 2026-12-29: they are
//! tried on made-up answers. The files' addresses were tried.\]

use super::{nothing_there, OneList};
use crate::addons::{games, Package, Place};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary};
use serde::Deserialize;
use std::sync::{Arc, OnceLock};

/// Whose it is and its name, of what others need.
const LOVELY: (&str, &str) = ("ethangreen-dev", "lovely-injector"); // (not shown)
const STEAMODDED: (&str, &str) = ("Steamodded", "smods"); // (not shown)
const TALISMAN: (&str, &str) = ("SpectralPack", "Talisman"); // (not shown)

/// Where the index's pictures are, as it was when the list was made of it.
const PICTURES: &str =
    "https://raw.githubusercontent.com/skyline69/balatro-mod-index/107c6be43a8fa52cde8e674e67e209b570aec445/mods";

/// A mod as the list has it.
#[derive(Deserialize)]
struct Mod {
    whose: String,
    key: String,
    name: String,
    author: String,
    url: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    day: Option<String>,
    #[serde(default)]
    folder: String,
    #[serde(default)]
    steamodded: bool,
    #[serde(default)]
    talisman: bool,
    #[serde(default)]
    about: String,
    /// Its folder in the index as an address has it, for one with a picture.
    #[serde(default)]
    picture: String,
}

/// What a mod's address leads to.
#[derive(Debug, PartialEq, Eq)]
enum File<'a> {
    /// A file of whichever release is the newest.
    Newest(&'a str),
    /// The project as it was at its newest release.
    Release(&'a str),
    /// The project as it is now, on this branch.
    Branch(&'a str),
    /// A file of one release, whose maker may put a newer one in its place.
    Fixed,
}

impl Mod {
    /// Its project on GitHub, `owner/name`, and what of it is the file.
    fn file(&self) -> Option<(&str, File<'_>)> {
        let path = self.url.strip_prefix("https://github.com/")?;
        let at = path.match_indices('/').nth(1)?.0;
        let (project, rest) = (&path[..at], &path[at + 1..]);
        let inner = |start: &str| rest.strip_prefix(start)?.strip_suffix(".zip"); // (not shown)
        let file = if let Some(branch) = inner("archive/refs/heads/") {
            File::Branch(branch)
        } else if let Some(tag) = inner("archive/refs/tags/") {
            File::Release(tag)
        } else if let Some(name) = rest.strip_prefix("releases/latest/download/") {
            File::Newest(name)
        } else {
            File::Fixed
        };
        Some((project, file))
    }

    /// The version the list has: for one that is a branch, the day of its last change.
    fn listed(&self) -> String {
        match self.file() {
            Some((_, File::Branch(_))) => self.day.as_deref().unwrap_or_default().replace('-', "."),
            _ => self.version.clone(),
        }
    }

    fn is(&self, (whose, key): (&str, &str)) -> bool {
        self.whose == whose && self.key == key
    }

    fn shown(&self) -> AppSummary {
        let game = games::with(games::Site::BalatroIndex);
        let id = games::on_the_list(game, &self.whose, &self.key);
        let mut app = super::made_for(AppSummary::new(id, &self.name), game, "Balatro Mod Index"); // (not shown)
        app.author = self.author.clone();
        app.summary = self.about.clone();
        app.icon_url = (!self.picture.is_empty()).then(|| format!("{PICTURES}/{}/thumbnail.jpg", self.picture));
        app.homepage = self.file().map(|(project, _)| format!("https://github.com/{project}")).unwrap_or_default();
        app.version = Some(self.listed()).filter(|version| !version.is_empty());
        app.restricted = crate::parental::speaks_of_adult_things([self.name.as_str(), self.about.as_str()]);
        app
    }
}

/// The list, the ones changed last before the others. (It says nothing of how many people
/// use one.) What the rest need comes last: it is installed with them.
fn mods() -> &'static [Mod] {
    static MODS: OnceLock<Vec<Mod>> = OnceLock::new();
    MODS.get_or_init(|| {
        let bundled = include_str!("../../../data/balatro-mods.json");
        let mut all: Vec<Mod> = serde_json::from_str(bundled).unwrap_or_default();
        let needed = |one: &Mod| [LOVELY, STEAMODDED, TALISMAN].iter().any(|other| one.is(*other));
        all.sort_by(|a, b| needed(a).cmp(&needed(b)).then_with(|| b.day.cmp(&a.day)));
        all
    })
}

/// The last change in GitHub's feed of a branch: its day, and the change itself.
fn last_change(feed: &str) -> Option<(String, String)> {
    let entry = feed.split_once("<entry>")?.1.split("</entry>").next()?;
    let change = entry.split_once("Commit/")?.1.split('<').next()?;
    let day = super::day(entry.split_once("<updated>")?.1.split('<').next())?;
    (change.len() == 40 && change.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| (day.replace('-', "."), change.to_string()))
}

pub(super) struct Balatro {
    http: Arc<dyn Http>,
}

impl Balatro {
    pub(super) fn new(http: Arc<dyn Http>) -> Balatro {
        Balatro { http }
    }

    /// The newest version of a mod, and the address of its file. The address holds that
    /// version and no other, so that what is fetched is what was offered.
    fn newest(&self, one: &Mod) -> Result<(String, String)> {
        let Some((project, file)) = one.file() else { return Err(Error::NotFound(one.url.clone())) };
        let page = format!("https://github.com/{project}");
        let tag = || -> Result<Option<String>> {
            let there = self.http.lands_at(&format!("{page}/releases/latest"))?;
            // (With no release there it leads to the empty list of them.)
            Ok(there.split_once("/releases/tag/").map(|(_, tag)| tag.to_string()))
        };
        // (As it is written in an address, and as people read it.)
        let read = |tag: &str| super::version(&crate::torrent::percent_decoded(&tag.replace('+', "%2B"))).to_string();
        Ok(match file {
            File::Newest(name) => {
                let tag = tag()?.ok_or_else(|| Error::NotFound(one.url.clone()))?;
                (read(&tag), format!("{page}/releases/download/{tag}/{name}"))
            }
            File::Release(_) => match tag()? {
                Some(tag) => (read(&tag), format!("{page}/archive/refs/tags/{tag}.zip")),
                None => (one.listed(), one.url.clone()),
            },
            File::Branch(branch) => {
                let feed = self.http.get(&format!("{page}/commits/{branch}.atom"))?;
                let (day, change) = last_change(&feed).ok_or_else(|| Error::NotFound(one.url.clone()))?;
                (day, format!("{page}/archive/{change}.zip"))
            }
            File::Fixed => (one.listed(), one.url.clone()),
        })
    }

    fn one(whose: &str, name: &str) -> Option<&'static Mod> {
        mods().iter().find(|one| one.is((whose, name)))
    }
}

impl OneList for Balatro {
    fn all(&self) -> Result<Vec<AppSummary>> {
        Ok(self.known())
    }

    fn known(&self) -> Vec<AppSummary> {
        mods().iter().map(Mod::shown).collect()
    }

    fn is_everywhere(&self) -> bool {
        true
    }

    fn version(&self, whose: &str, name: &str) -> Option<String> {
        Some(self.newest(Balatro::one(whose, name)?).ok()?.0)
    }

    fn package(&self, id: AppId, whose: &str, name: &str, wanted: Option<&str>) -> Result<Package> {
        let one = Balatro::one(whose, name).ok_or_else(|| nothing_there(&id))?;
        let (version, url) = self.newest(one)?;
        super::only_the_newest(wanted, &version)?;
        let game = games::with(games::Site::BalatroIndex);
        let itself = one.is(LOVELY);
        let mut needs = Vec::new();
        let mut need = |needed: bool, (whose, name): (&str, &str)| {
            if needed && !one.is((whose, name)) {
                needs.push((games::on_the_list(game, whose, name), String::new()));
            }
        };
        need(true, LOVELY);
        need(one.steamodded || one.talisman, STEAMODDED);
        need(one.talisman, TALISMAN);
        Ok(Package {
            id,
            name: one.name.clone(),
            file_name: format!("{}-{version}.zip", one.key),
            version,
            url,
            size: None,
            // (Neither the index nor GitHub's addresses say one.)
            sha256: None,
            place: if itself { Place::Lovely } else { Place::Balatro { folder: one.folder.clone() } },
            needs,
            others: Vec::new(),
        })
    }

    fn about(&self, _: &str, _: &str) -> Result<Option<String>> {
        // (What there is of it is its summary.)
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GitHub, as far as it is asked here.
    struct GitHub;
    impl Http for GitHub {
        fn get(&self, url: &str) -> Result<String> {
            assert!(url.starts_with("https://github.com/") && url.ends_with(".atom"), "{url}");
            Ok("<feed><updated>2026-12-01T01:02:03Z</updated><entry>\n<id>tag:github.com,2008:Grit::Commit/0123456789abcdef0123456789abcdef01234567</id>\n<updated>2026-11-30T09:00:00Z</updated></entry><entry><id>x</id></entry></feed>".into())
        }
        fn lands_at(&self, url: &str) -> Result<String> {
            Ok(url.replace("/latest", "/tag/v9.1+b"))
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

    fn package(whose: &str, name: &str, wanted: Option<&str>) -> Result<Package> {
        let id = games::on_the_list(games::with(games::Site::BalatroIndex), whose, name);
        Balatro::new(Arc::new(GitHub)).package(id, whose, name, wanted)
    }

    fn needs(package: &Package) -> Vec<&str> {
        package.needs.iter().map(|(id, _)| id.key.rsplit('/').next().unwrap()).collect()
    }

    #[test]
    fn the_whole_list_can_be_read_and_every_file_is_on_github() {
        let all = Balatro::new(Arc::new(GitHub)).all().unwrap();
        assert!(all.len() > 400, "{}", all.len());
        for (one, app) in mods().iter().zip(&all) {
            assert!(crate::model::valid_key(app.id.source, &app.id.key), "{}", app.id);
            let (project, _) = one.file().unwrap_or_else(|| panic!("{}", one.url));
            assert_eq!(project.split('/').count(), 2, "{}", one.url);
            assert!(!one.folder.is_empty() || one.is(LOVELY), "{}", one.name);
            // Its folder in the index, one part of an address however it is spelt.
            let folder = &one.picture;
            assert!(folder.is_ascii() && !folder.contains(['/', '?', '#', ' ', '"']), "{folder}");
            assert_eq!(app.icon_url.is_some(), !folder.is_empty(), "{}", one.name);
        }
        let mut ids: Vec<_> = all.iter().map(|app| &app.id.key).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len(), "each has an id of its own");
        // What the rest need is there, and is not what is shown first.
        for needed in [LOVELY, STEAMODDED, TALISMAN] {
            assert!(mods().iter().position(|one| one.is(needed)) > Some(400), "{needed:?}");
        }
    }

    #[test]
    fn a_mods_file_is_the_newest_one_and_says_which_that_is() {
        // A file of the newest release, a release as a whole, a branch, and one that stays.
        let brainstorm = package("ABGamma", "Brainstorm-Rerolled", None).unwrap();
        assert_eq!(brainstorm.version, "v9.1+b");
        assert_eq!(
            brainstorm.url,
            "https://github.com/ABGamma/Brainstorm-Rerolled/releases/download/v9.1+b/Brainstorm-Rerolled.zip"
        );
        assert_eq!(brainstorm.place, Place::Balatro { folder: "Brainstorm-Rerolled".into() });
        assert_eq!(needs(&brainstorm), ["lovely-injector"]);
        let steamodded = package("Steamodded", "smods", None).unwrap();
        assert_eq!(steamodded.url, "https://github.com/Steamodded/smods/archive/refs/tags/v9.1+b.zip");
        assert_eq!(needs(&steamodded), ["lovely-injector"]);
        let fox = package("1RedOne", "FickleFox", None).unwrap();
        assert_eq!(fox.version, "2026.11.30", "the day of its last change, not of the feed");
        assert_eq!(
            fox.url,
            "https://github.com/1RedOne/FickleFox/archive/0123456789abcdef0123456789abcdef01234567.zip"
        );
        let silly = package("1988Koi", "Silly-Jokers", None).unwrap();
        assert_eq!(silly.url, "https://github.com/1988Koi/Silly-Jokers/releases/download/Mod/sillyjokers.zip");
        assert_eq!(needs(&silly), ["lovely-injector", "smods", "Talisman"]);
        let lovely = package("ethangreen-dev", "lovely-injector", None).unwrap();
        assert_eq!((lovely.place, lovely.needs.len()), (Place::Lovely, 0));
        // Only the newest is there to be had.
        assert!(package("1RedOne", "FickleFox", Some("2026.11.30")).is_ok());
        assert!(matches!(package("1RedOne", "FickleFox", Some("2026.01.02")), Err(Error::NotFound(_))));
        assert!(matches!(package("ann", "Nothing", None), Err(Error::NotFound(_))));
    }
}
