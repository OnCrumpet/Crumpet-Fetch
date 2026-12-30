//! Which AppStream id an installed-from-a-repository package or a GitHub project has.
//!
//! Ratings are keyed by AppStream id (`org.mozilla.firefox`), while the store knows
//! apps as package names and repositories. Distributions ship a catalog that links
//! them, and it is already on disk: XML on Arch (`archlinux-appstream-data`), YAML
//! ("DEP-11") on Debian and Ubuntu. Reading it costs no network requests.
//!
//! Of every entry a few things are kept: its id, its package, what it is filed under, the
//! devices and the age it is for, its maker and its other pages. The rest (descriptions,
//! pictures, what is new) is read when an app's page asks for it, see [`entry_of_package`].
//! The formats were read from AppStream's documentation
//! (<https://github.com/ximion/appstream>, `docs/xml`), and tried on the catalogs of Arch
//! (2026-12-27), Debian 13 and Ubuntu 24.04.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

pub mod component;
pub mod relations;
pub mod yaml;

#[derive(Debug, Default)]
pub struct Components {
    by_package: HashMap<String, String>,
    /// `github.com/owner/repo`, lower-cased.
    by_repo: HashMap<String, String>,
    /// What each package's app is filed under: freedesktop's categories.
    categories: HashMap<String, Vec<String>>,
    /// What each package's app's makers declare about the devices it is for.
    relations: HashMap<String, relations::Relations>,
    /// And what each package's app's page shows beside its name.
    facts: HashMap<String, Facts>,
    /// How well the entry each package's app was read from suits it (see `suits`).
    suited: HashMap<String, Suits>,
}

/// How well an entry suits the package it names, the better the higher. Several apps may
/// come in one package (LibreOffice's Base with its Writer, a game with its map editor),
/// and the package is about the one that is called as it is.
type Suits = (u8, bool, u32);

/// `rated`: does it say what age it is for? `length`: how much there is of it. A program
/// that comes beside another says little of itself, so the one that says far more goes first;
/// lengths count by the power of two they reach, so that between two of about the same
/// length the catalog's order mostly stands.
fn suits(package: &str, id: &str, name: &str, rated: bool, length: usize) -> Suits {
    let id = id.trim().trim_end_matches(".desktop"); // (not shown)
    let (package, name) = (crate::merge::squashed(package), crate::merge::squashed(name));
    let last = crate::merge::squashed(id.rsplit('.').next().unwrap_or(id));
    let begins = |long: &str, short: &str| short.chars().count() >= 3 && long.starts_with(short);
    let called = match () {
        _ if package == last || package == name => 3,
        // `libreoffice-fresh` is LibreOffice, `openmw` the OpenMW Launcher.
        _ if begins(&package, &last) || begins(&package, &name) => 2,
        _ if begins(&last, &package) || begins(&name, &package) => 1,
        _ => 0,
    };
    (called, rated, length.max(1).ilog2())
}

/// What a catalog says of an app that its page shows beside its name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// Who makes it, as they write it themselves.
    pub developer: String,
    /// Its other pages: where to report a problem, to donate, its code, its help (see
    /// [`component::page`]).
    pub links: Vec<(&'static str, String)>,
    /// The youngest age it is for, by its own content rating: the highest, where several
    /// apps come in one package.
    pub min_age: Option<u8>,
}

/// One app of a catalog, as far as every one of them is read.
#[derive(Default)]
struct Entry {
    id: String,
    name: String,
    /// How long all it says is.
    length: usize,
    packages: Vec<String>,
    /// Its homepage and where its code is.
    urls: Vec<String>,
    categories: Vec<String>,
    relations: relations::Relations,
    facts: Facts,
}

/// Its links, of all the addresses it names.
fn links_of(urls: impl Iterator<Item = (String, String)>) -> Vec<(&'static str, String)> {
    urls.filter(|(_, url)| url.starts_with("https://") && url.len() < 600)
        .filter_map(|(kind, url)| Some((component::page(&kind)?, url)))
        .collect()
}

/// Where distributions keep their catalogs, current locations first.
pub fn system_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for base in [
        "/usr/share/swcatalog",
        "/var/lib/swcatalog",
        "/var/cache/swcatalog",
        "/usr/share/app-info",
        "/var/lib/app-info",
    ] {
        for kind in ["xml", "xmls", "yaml"] {
            dirs.push(PathBuf::from(base).join(kind));
        }
    }
    dirs
}

/// `github.com/owner/repo` from an address, when it is a GitHub repository's.
fn repo_key(url: &str) -> Option<String> {
    let rest = url.trim().trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
    let path = rest.strip_prefix("github.com/")?;
    let mut parts = path.split(['/', '?', '#']).filter(|p| !p.is_empty());
    let (owner, repo) = (parts.next()?, parts.next()?);
    Some(format!("github.com/{owner}/{}", repo.trim_end_matches(".git")).to_lowercase())
}

impl Components {
    pub fn load(dirs: &[PathBuf]) -> Components {
        let mut all = Components::default();
        for (name, text) in catalogs(dirs) {
            match name.contains(".xml") {
                true => all.add_xml(&text),
                false => all.add_yaml(&text),
            }
        }
        all
    }

    pub fn is_empty(&self) -> bool {
        self.by_package.is_empty() && self.by_repo.is_empty()
    }

    /// The freedesktop categories of the app a package installs, as the catalog files it.
    pub fn categories_of_package(&self, package: &str) -> &[String] {
        self.categories.get(package).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Is any package's app filed under these categories (by `wanted`)?
    pub fn any_in(&self, wanted: impl Fn(&[String]) -> bool) -> bool {
        self.categories.values().any(|names| wanted(names))
    }

    /// Every package whose app is filed under these categories (by `wanted`), by name.
    pub fn packages_in(&self, wanted: impl Fn(&[String]) -> bool) -> Vec<&str> {
        let mut found: Vec<&str> =
            self.categories.iter().filter(|(_, names)| wanted(names)).map(|(package, _)| package.as_str()).collect();
        found.sort_unstable();
        found
    }

    /// What the makers of the app a package installs declare about the devices it is
    /// for (nothing, where they declare nothing).
    pub fn controls_of_package(&self, package: &str) -> crate::model::Controls {
        self.relations.get(package).map(relations::Relations::controls).unwrap_or_default()
    }

    /// What the catalog says of a package's app for its page (nothing, where it has none).
    pub fn facts_of_package(&self, package: &str) -> Facts {
        self.facts.get(package).cloned().unwrap_or_default()
    }

    pub fn id_of_package(&self, package: &str) -> Option<&str> {
        self.by_package.get(package).map(String::as_str)
    }

    /// `owner/repo` on GitHub.
    pub fn id_of_repo(&self, key: &str) -> Option<&str> {
        self.by_repo.get(&format!("github.com/{}", key.to_lowercase())).map(String::as_str)
    }

    fn add(&mut self, entry: Entry) {
        let id = entry.id.trim();
        if id.is_empty() {
            return;
        }
        for package in entry.packages.iter().map(|package| package.trim()) {
            let suits = suits(package, id, &entry.name, entry.facts.min_age.is_some(), entry.length);
            let better = self.suited.get(package).is_none_or(|before| suits > *before);
            let of = || package.to_string();
            // (One that says nothing of a thing leaves what another said of it.)
            if !entry.relations.is_empty() && (better || !self.relations.contains_key(package)) {
                self.relations.insert(of(), entry.relations.clone());
            }
            if !entry.categories.is_empty() && (better || !self.categories.contains_key(package)) {
                self.categories.insert(of(), entry.categories.clone());
            }
            let age = self.facts.get(package).and_then(|facts| facts.min_age).max(entry.facts.min_age);
            if better {
                self.suited.insert(of(), suits);
                self.by_package.insert(of(), id.to_string());
                self.facts.insert(of(), entry.facts.clone());
            }
            self.facts.entry(of()).or_default().min_age = age;
        }
        for key in entry.urls.iter().filter_map(|u| repo_key(u)) {
            self.by_repo.entry(key).or_insert_with(|| id.to_string());
        }
    }

    /// AppStream catalog XML: `<component><id>..</id><pkgname>..</pkgname><url type=..>..</url>`.
    pub fn add_xml(&mut self, text: &str) {
        // (Cut as `component::apps` cuts them, so that both weigh the same length.)
        for component in text.split("<component ").skip(1) {
            let component = component.split("</component>").next().unwrap_or(component);
            // Only applications people start; codecs, fonts and drivers have no ratings.
            let kind = component.split('>').next().unwrap_or("");
            if !(kind.contains("desktop") || kind.contains("console-application") || kind.contains("web-application")) {
                continue;
            }
            let texts = |tag: &str| -> Vec<String> {
                component
                    .split(&format!("<{tag}"))
                    .skip(1)
                    .filter_map(|rest| {
                        // `<pkgname>x</pkgname>` or `<url type="homepage">x</url>`, not `<pkgnames>`.
                        let after = rest
                            .strip_prefix('>')
                            .or_else(|| rest.strip_prefix(' ').and_then(|r| r.split_once('>').map(|(_, t)| t)))?;
                        Some(after.split('<').next()?.trim().replace("&amp;", "&"))
                    })
                    .collect()
            };
            let urls: Vec<(String, String)> = component
                .split("<url")
                .skip(1)
                .filter_map(|rest| {
                    let (attributes, after) = rest.split_once('>')?;
                    let kind = attributes.split("type=\"").nth(1)?.split('"').next()?;
                    let url = crate::source::flathub::decode_entities(after.split('<').next().unwrap_or("").trim());
                    Some((kind.to_string(), url))
                })
                .collect();
            let Some(id) = texts("id").into_iter().next() else { continue };
            self.add(Entry {
                id,
                name: texts("name").into_iter().next().unwrap_or_default(),
                length: component.len(),
                packages: texts("pkgname"),
                categories: texts("category"),
                relations: relations::Relations::from_xml(component),
                facts: Facts {
                    developer: component::maker(component),
                    links: links_of(urls.iter().cloned()),
                    min_age: component::age_of(component),
                },
                urls: urls.into_iter().filter(|(kind, _)| names_the_project(kind)).map(|(_, url)| url).collect(),
            });
        }
    }

    /// DEP-11 YAML: documents separated by `---`, with `ID:`, `Package:` and a `Url:` block.
    pub fn add_yaml(&mut self, text: &str) {
        // (Cut as `entry_of_package` cuts them.)
        for document in text.split("\n---\n") {
            let value = |key: &str| document.lines().find_map(|line| line.strip_prefix(key)).map(plain).unwrap_or("");
            if !value("Type:").contains("application") {
                continue;
            }
            let part = |name: &str| yaml::part(document, name).and_then(|part| yaml::read(part).get(name).cloned());
            // (Lists made before AppStream 1.0, Ubuntu 24.04's among them, write the name
            // by itself.)
            let developer = || -> Option<String> {
                let now = part("Developer").and_then(|developer| developer.get("name").cloned());
                Some(now.or_else(|| part("DeveloperName"))?.get("C")?.text()?.to_string())
            };
            let urls: Vec<(String, String)> = part("Url")
                .iter()
                .flat_map(yaml::Node::entries)
                .filter_map(|(kind, url)| Some((kind.clone(), url.text()?.to_string())))
                .collect();
            let categories = part("Categories");
            let categories = categories.iter().flat_map(yaml::Node::list).filter_map(yaml::Node::text);
            self.add(Entry {
                id: value("ID:").to_string(),
                name: part("Name").and_then(|name| Some(name.get("C")?.text()?.to_string())).unwrap_or_default(),
                length: document.len(),
                packages: vec![value("Package:").to_string()].into_iter().filter(|name| !name.is_empty()).collect(),
                categories: categories.map(str::to_string).collect(),
                relations: relations::Relations::from_yaml(document),
                facts: Facts {
                    developer: developer().unwrap_or_default(),
                    links: links_of(urls.iter().cloned()),
                    min_age: part("ContentRating").as_ref().and_then(component::age_in),
                },
                urls: urls.into_iter().filter(|(kind, _)| names_the_project(kind)).map(|(_, url)| url).collect(),
            });
        }
    }
}

/// A value on the line of its name, without the quotes it may stand in.
fn plain(value: &str) -> &str {
    value.trim().trim_matches(['\'', '"'])
}

/// Is this the address of the project itself, by which it is known?
fn names_the_project(kind: &str) -> bool {
    ["homepage", "vcs-browser"].contains(&kind) // (not shown)
}

/// Everything the catalog in these folders says of a package's app, in `language` (a
/// client's code). Its files are read for it: a tenth of a second or two, for one page.
/// Of several apps in the package it is the one the package is about, with the highest age
/// any of them is for: the same one as `Components` takes. Of two lists that have that app
/// (Ubuntu's and that of its updates), the one that knows the newer version is read.
pub fn entry_of_package(dirs: &[PathBuf], package: &str, language: &str) -> Option<component::Component> {
    let mut best: Option<(Suits, String)> = None;
    // Each app of the package, as the list that knows its newest version has it.
    let mut apps: Vec<((String, usize), component::Component)> = Vec::new();
    let mut age = None;
    let mut found = |entry: &str, read: &dyn Fn(&str) -> Option<component::Component>| {
        // (A package is called after the name in English, not after a translation.)
        let (Some(app), Some(english)) = (read(language), read("")) else { return };
        age = age.max(app.min_age);
        let suited = suits(package, &app.id, &english.name, app.min_age.is_some(), entry.len());
        if best.as_ref().is_none_or(|(before, _)| suited > *before) {
            best = Some((suited, app.id.clone()));
        }
        let date = app.versions.iter().map(|version| version.date.as_str()).max().unwrap_or("").to_string();
        let newness = (date, entry.len());
        match apps.iter_mut().find(|(_, known)| known.id == app.id) {
            None => apps.push((newness, app)),
            Some(known) if newness > known.0 => *known = (newness, app),
            Some(_) => {}
        }
    };
    for (name, text) in catalogs(dirs) {
        if name.contains(".xml") {
            let media = text.split_once("<component ").map_or("", |(start, _)| start);
            let media = media.split("media_baseurl=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or("");
            let named = format!("<pkgname>{package}</pkgname>");
            for entry in component::apps(&text).filter(|entry| entry.contains(&named)) {
                found(entry, &|language| {
                    component::Component::read_with(entry, language, media).map(|app| near(app, media))
                });
            }
        } else {
            let start = text.split("\n---\n").next().unwrap_or("");
            let media = start.lines().find_map(|line| line.strip_prefix("MediaBaseUrl:")).map(plain).unwrap_or("");
            let named = |entry: &&str| {
                let value = |key: &str| entry.lines().find_map(|line| line.strip_prefix(key)).map(plain);
                value("Package:") == Some(package) && value("Type:").is_some_and(|kind| kind.contains("application"))
            };
            for entry in text.split("\n---\n").filter(named) {
                found(entry, &|language| {
                    component::Component::read_yaml(entry, language, media).map(|app| near(app, media))
                });
            }
        }
    }
    let (_, id) = best?;
    let (_, mut app) = apps.into_iter().find(|(_, app)| app.id == id)?;
    app.min_age = age;
    Some(app)
}

/// The app with only those of its pictures that the distribution keeps itself (`media`), or
/// that are at GitHub: the rest are wherever its makers put them, and each of those places
/// would learn who looks at the app.
fn near(mut app: component::Component, media: &str) -> component::Component {
    let own = format!("{}/", media.trim_end_matches('/'));
    let theirs = |url: &String| media.starts_with("https://") && url.starts_with(&own);
    let kept = |url: String| if theirs(&url) { Some(url) } else { crate::screenshots::at_github(&url) };
    app.screenshots = app.screenshots.into_iter().filter_map(kept).collect();
    app
}

/// Everything the file an installed app brings of itself says (`/usr/share/metainfo`).
pub fn entry_of_metainfo(text: &str, language: &str) -> Option<component::Component> {
    component::Component::read(component::apps(text).next()?, language).map(|app| near(app, ""))
}

/// The catalog's files in these folders, one after the other: the name of each, in small
/// letters, and what is in it.
fn catalogs(dirs: &[PathBuf]) -> impl Iterator<Item = (String, String)> + '_ {
    let files = dirs.iter().filter_map(|dir| std::fs::read_dir(dir).ok()).flatten().flatten().map(|entry| entry.path());
    files.filter_map(|path| {
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        let known = [".xml", ".xml.gz", ".yml", ".yml.gz"].iter().any(|ending| name.ends_with(ending));
        Some((name, read_maybe_gz(&path).filter(|_| known)?))
    })
}

/// How each app in an AppStream catalog's XML is used, by its id, where its makers
/// declare anything of it.
pub fn controls_by_id(text: &str) -> HashMap<String, crate::model::Controls> {
    let mut found = HashMap::new();
    for component in text.split("<component").skip(1) {
        let Some(relations) = relations::Relations::of_component(component) else { continue };
        let controls = relations.controls();
        let id = component.split("<id>").nth(1).and_then(|rest| rest.split('<').next()).unwrap_or("").trim();
        if !id.is_empty() && controls != crate::model::Controls::default() {
            found.insert(id.strip_suffix(".desktop").unwrap_or(id).to_string(), controls);
        }
    }
    found
}

/// An app as an AppStream catalog describes it: enough for a tile.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub developer: String,
    /// A picture on the catalog's own server (`<icon type="remote">`), the largest.
    pub icon_url: Option<String>,
    pub categories: Vec<String>,
}

/// The apps people open in an AppStream catalog's XML whose freedesktop categories
/// `wanted` accepts, in the catalog's order. Names are the untranslated ones.
pub fn listed_in(text: &str, wanted: impl Fn(&[String]) -> bool) -> Vec<Listed> {
    let mut found = Vec::new();
    for component in text.split("<component").skip(1) {
        let component = component.split("</component>").next().unwrap_or(component);
        let kind = component.split('>').next().unwrap_or("");
        if !kind.contains("desktop") {
            continue;
        }
        // Each `<tag>text</tag>` with no attributes: the untranslated one.
        let plain = |tag: &str| -> Vec<String> {
            component
                .split(&format!("<{tag}>"))
                .skip(1)
                .filter_map(|rest| rest.split(&format!("</{tag}>")).next())
                .map(|text| crate::source::flathub::strip_html(text).trim().to_string())
                .collect()
        };
        let categories = plain("category");
        if !wanted(&categories) {
            continue;
        }
        let (Some(id), Some(name)) = (plain("id").into_iter().next(), plain("name").into_iter().next()) else {
            continue;
        };
        // The developer's own `<name>` comes after the app's.
        let developer = component
            .split("<developer")
            .nth(1)
            .and_then(|rest| rest.split("<name>").nth(1))
            .and_then(|rest| rest.split("</name>").next())
            .map(|text| crate::source::flathub::strip_html(text).trim().to_string())
            .unwrap_or_default();
        let icon_url = component
            .split("<icon")
            .skip(1)
            .filter_map(|rest| {
                let (attributes, after) = rest.split_once('>')?;
                let size: u32 = attributes.split("width=\"").nth(1)?.split('"').next()?.parse().ok()?;
                let url = after.split('<').next()?.trim();
                (attributes.contains("type=\"remote\"") && url.starts_with("https://")).then(|| (size, url.to_string()))
            })
            .max_by_key(|(size, _)| *size)
            .map(|(_, url)| url);
        let summary = plain("summary").into_iter().next().unwrap_or_default();
        found.push(Listed { id, name, summary, developer, icon_url, categories });
    }
    found
}

/// The text of a file, unpacked when it is gzip. Catalogs are tens of megabytes at most.
pub(crate) fn read_maybe_gz(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut text = String::new();
        flate2::read::GzDecoder::new(&bytes[..]).take(256 * 1024 * 1024).read_to_string(&mut text).ok()?;
        Some(text)
    } else {
        String::from_utf8(bytes).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0"?>
<components version="0.16" origin="archlinux-arch-extra">
  <component type="desktop-application">
    <id>org.mozilla.firefox</id>
    <pkgname>firefox</pkgname>
    <name>Firefox</name>
    <categories>
      <category>Network</category>
      <category>WebBrowser</category>
    </categories>
    <url type="homepage">https://www.mozilla.org/firefox/</url>
  </component>
  <component type="desktop-application">
    <id>io.example.Notes.desktop</id>
    <pkgname>notes</pkgname>
    <pkgname>notes-git</pkgname>
    <url type="bugtracker">https://github.com/wrong/place/issues</url>
    <url type="vcs-browser">https://github.com/Example/Notes</url>
  </component>
  <component type="codec">
    <id>org.example.codec</id>
    <pkgname>some-codec</pkgname>
  </component>
</components>"#;

    const YAML: &str = "---\nFile: DEP-11\nVersion: '1.0'\nOrigin: ubuntu-noble-main\n---\nType: desktop-application\nID: org.gnome.Calculator\nPackage: gnome-calculator\nName:\n  C: Calculator\nCategories:\n  - Utility\n  - Calculator\nUrl:\n  homepage: https://github.com/GNOME/gnome-calculator\n---\nType: font\nID: org.example.font\nPackage: fonts-example\n";

    #[test]
    fn a_catalogs_apps_are_read_with_enough_for_a_tile() {
        let xml = r#"<components>
  <component type="desktop-application">
    <id>ca.littlesvr.asunder</id>
    <name>Asunder</name>
    <name xml:lang="de">Asunder (de)</name>
    <summary>A graphical Audio CD ripper &amp; encoder</summary>
    <developer id="ca.littlesvr"><name>Andrew Smith et al.</name></developer>
    <icon height="64" type="remote" width="64">https://dl.flathub.org/media/a/64/x.png</icon>
    <icon height="128" type="remote" width="128">https://dl.flathub.org/media/a/128/x.png</icon>
    <icon height="128" type="cached" width="128">x.png</icon>
    <categories><category>AudioVideo</category><category>Audio</category></categories>
  </component>
  <component type="desktop-application"><id>org.example.Game</id><name>Game</name>
    <categories><category>Game</category></categories></component>
  <component type="runtime"><id>org.example.Platform</id><name>Platform</name></component>
</components>"#;
        let audio = listed_in(xml, |names| names.iter().any(|n| n == "Audio"));
        assert_eq!(audio.len(), 1);
        let app = &audio[0];
        assert_eq!((app.id.as_str(), app.name.as_str()), ("ca.littlesvr.asunder", "Asunder"));
        assert_eq!(app.summary, "A graphical Audio CD ripper & encoder");
        assert_eq!(app.developer, "Andrew Smith et al.");
        assert_eq!(app.icon_url.as_deref(), Some("https://dl.flathub.org/media/a/128/x.png"), "the largest remote one");
        assert_eq!(listed_in(xml, |_| true).len(), 2, "apps only, not runtimes");
    }

    #[test]
    fn what_its_makers_declare_comes_with_each_package() {
        let mut c = Components::default();
        // postmarketOS's catalog is XML (Alpine), Debian's DEP-11 YAML.
        c.add_xml(
            r#"<components><component type="desktop-application"><id>org.gnome.Calls</id><pkgname>gnome-calls</pkgname>
            <requires><display_length compare="ge">360</display_length></requires>
            <recommends><control>touch</control></recommends></component>
            <component type="desktop-application"><id>org.example.Cad</id><pkgname>cad</pkgname>
            <requires><control>pointing</control><control>keyboard</control></requires></component></components>"#,
        );
        c.add_yaml("---\nType: desktop-application\nID: org.kde.kasts\nPackage: kasts\nRecommends:\n  - display_length: '>= 360'\nSupports:\n  - control: touch\n");
        assert!(c.controls_of_package("gnome-calls").touch);
        assert!(c.controls_of_package("kasts").touch);
        assert!(c.controls_of_package("cad").needs_mouse);
        // Nothing declared, or not in the catalog: nothing known.
        assert_eq!(c.controls_of_package("firefox"), crate::model::Controls::default());
    }

    #[test]
    fn packages_and_repositories_are_linked_to_their_ids() {
        let mut c = Components::default();
        c.add_xml(XML);
        c.add_yaml(YAML);
        assert_eq!(c.id_of_package("firefox"), Some("org.mozilla.firefox"));
        // What each is filed under, from either kind of catalog.
        assert_eq!(c.categories_of_package("firefox"), ["Network", "WebBrowser"]);
        assert_eq!(c.categories_of_package("gnome-calculator"), ["Utility", "Calculator"]);
        assert!(c.categories_of_package("notes").is_empty());
        assert_eq!(c.packages_in(|names| names.iter().any(|n| n == "WebBrowser")), ["firefox"]);
        assert_eq!(c.id_of_package("notes-git"), Some("io.example.Notes.desktop"));
        assert_eq!(c.id_of_repo("example/notes"), Some("io.example.Notes.desktop"), "whatever its case");
        assert_eq!(c.id_of_repo("wrong/place"), None, "a bug tracker is not the project's home");
        assert_eq!(c.id_of_package("gnome-calculator"), Some("org.gnome.Calculator"));
        assert_eq!(c.id_of_repo("GNOME/gnome-calculator"), Some("org.gnome.Calculator"));
        assert_eq!(c.id_of_package("some-codec"), None, "only applications");
        assert_eq!(c.id_of_package("fonts-example"), None);
        assert_eq!(c.id_of_package("unknown"), None);
    }

    /// As Debian writes its catalog: lists as far in as their names, pictures on the
    /// server the first lines name.
    const DEBIAN: &str = "---\nFile: DEP-11\nVersion: '1.0'\nOrigin: debian-trixie-main\nMediaBaseUrl: https://appstream.debian.org/media/trixie\n---\nType: desktop-application\nID: org.example.Kettle\nPackage: kettle\nName:\n  C: Kettle\n  de: Kessel\nSummary:\n  C: Boils & steeps\nDescription:\n  C: >-\n    <p>Boils water, and\n    steeps.</p>\n\n    <ul>\n      <li>Tea</li>\n    </ul>\n  de: >-\n    <p>Kocht Wasser.</p>\nDeveloper:\n  name:\n    de: Das Team\n    C: The Tea People\nProjectLicense: MIT\nCategories:\n- Utility\n- Kitchen\nUrl:\n  homepage: https://github.com/Tea/kettle\n  donation: https://tea.example/give\n  bugtracker: http://tea.example/plain\nIcon:\n  cached:\n  - name: kettle.png\n    width: 64\n    height: 64\n  remote:\n  - url: org/kettle/icon.png\n    width: 128\n    height: 128\nScreenshots:\n- default: true\n  caption: {}\n  thumbnails:\n  - url: org/kettle/shot@624.png\n    width: 624\n    height: 351\n  - url: org/kettle/shot@1248.png\n    width: 1248\n    height: 702\nReleases:\n- version: '2.0'\n  type: stable\n  unix-timestamp: 1748736000\n  description:\n    C: >-\n      <p>Hotter.</p>\n- version: 1.0\nContentRating:\n  oars-1.1:\n    violence-bloodshed: intense\n    social-chat: mild\n---\nType: addon\nID: org.example.Kettle.Addon\nPackage: kettle-addon\nName:\n  C: Addon\n";

    #[test]
    fn debians_catalog_is_read_as_debian_writes_it() {
        let mut c = Components::default();
        c.add_yaml(DEBIAN);
        assert_eq!(c.categories_of_package("kettle"), ["Utility", "Kitchen"], "lists as far in as their names");
        let facts = c.facts_of_package("kettle");
        assert_eq!(facts.developer, "The Tea People");
        assert_eq!(facts.links, [("donate", "https://tea.example/give".to_string())], "https only");
        assert_eq!(facts.min_age, Some(18));
        assert_eq!(c.id_of_repo("tea/kettle"), Some("org.example.Kettle"));
        assert_eq!(c.facts_of_package("kettle-addon"), Facts::default());
        // (As Ubuntu 24.04's was still written.)
        let older = DEBIAN.replace("Developer:\n  name:\n    de: Das Team\n    C:", "DeveloperName:\n  C:");
        let mut before = Components::default();
        before.add_yaml(&older);
        assert_eq!(before.facts_of_package("kettle").developer, "The Tea People");

        let dir = std::env::temp_dir().join(format!("crumpet-dep11-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main_Components-amd64.yml"), DEBIAN).unwrap();
        let read = |package: &str, language: &str| entry_of_package(std::slice::from_ref(&dir), package, language);
        let app = read("kettle", "en").unwrap();
        assert_eq!((app.name.as_str(), app.summary.as_str()), ("Kettle", "Boils & steeps"));
        assert!(app.description.starts_with("Boils water, and steeps."), "{}", app.description);
        assert!(app.description.contains("Tea"));
        assert_eq!(app.screenshots, ["https://appstream.debian.org/media/trixie/org/kettle/shot@1248.png"]);
        assert_eq!(app.icon_url.as_deref(), Some("https://appstream.debian.org/media/trixie/org/kettle/icon.png"));
        assert_eq!((app.license.as_deref(), app.min_age), (Some("MIT"), Some(18)));
        let versions: Vec<_> = app.versions.iter().map(|v| (&*v.version, &*v.date, &*v.notes)).collect();
        assert_eq!(versions, [("2.0", "2025-06-01", "Hotter."), ("1.0", "", "")]);
        let german = read("kettle", "de").unwrap();
        assert_eq!((german.name.as_str(), german.developer.as_str()), ("Kessel", "Das Team"));
        assert_eq!(german.description, "Kocht Wasser.");
        assert!(read("kettle-addon", "en").is_none(), "no app of its own");
        assert!(read("ket", "en").is_none(), "part of another's name");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn of_several_apps_in_a_package_the_one_it_is_named_after_is_read() {
        let dir = std::env::temp_dir().join(format!("crumpet-several-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // As Arch has LibreOffice and Freeciv: what comes with it is listed first.
        let one = |id: &str, package: &str, name: &str, words: &str, more: &str| {
            format!(
                "<component type=\"desktop-application\"><id>{id}</id><pkgname>{package}</pkgname><name>{name}</name>\
                     <description><p>{words}</p></description>{more}</component>"
            )
        };
        let rated = "<content_rating type=\"oars-1.1\"><content_attribute id=\"violence-fantasy\">intense</content_attribute></content_rating>";
        let calm = "<content_rating type=\"oars-1.1\"/><developer id=\"x\"><name>Beside Ltd</name></developer>";
        let released = "<releases><release version=\"9\" timestamp=\"1758736000\"/></releases>";
        let xml = [
            one(
                "org.office.Base",
                "office-fresh",
                "Office Base",
                "Databases, and much more of it than of the other",
                "",
            ),
            one("org.office.Office", "office-fresh", "Office", "All of it", ""),
            one("org.civ.mods", "civ", "Pack installer", "Installs packs", calm),
            one("org.civ.Game", "civ", "Civ", "Build a world", rated),
            one("org.viewer.View", "shelf", "Shelf Viewer", "Shows", ""),
            one("shelf-gui", "shelf", "shelf", "Keeps books", ""),
            one("org.pair.one", "pair", "Helper", "Little", ""),
            one("org.pair.two", "pair", "Studio", &"Much to say of itself. ".repeat(40), ""),
            one("org.even.one", "even", "Red", "About as long", ""),
            one("org.even.two", "even", "Tan", "About as long as that", ""),
            one("org.dated.one", "dated", "Showcase", &"Much to say of itself. ".repeat(40), ""),
            one("org.dated.two", "dated", "Printer", "Little, but new", released),
            one("org.calm.Calm", "calm", "Calm", "For everyone", calm),
            one("org.calm.wild", "calm", "Beside it", "For adults", rated),
        ];
        std::fs::write(dir.join("extra.xml"), format!("<components>{}</components>", xml.concat())).unwrap();
        let read = |package: &str| entry_of_package(std::slice::from_ref(&dir), package, "en").unwrap();
        let all = Components::load(std::slice::from_ref(&dir));
        for (package, id, words) in [
            ("office-fresh", "org.office.Office", "All of it"),
            ("civ", "org.civ.Game", "Build a world"),
            ("shelf", "shelf-gui", "Keeps books"),
            ("even", "org.even.one", "About as long"),
        ] {
            assert_eq!((read(package).id.as_str(), read(package).description.as_str()), (id, words), "{package}");
            assert_eq!(all.id_of_package(package), Some(id), "{package}: the list and the page agree");
        }
        // Neither is called as the package is: the one that says far more of itself.
        assert_eq!((read("pair").id.as_str(), all.id_of_package("pair")), ("org.pair.two", Some("org.pair.two")));
        // Nor does a newer version make another app of it the package's.
        assert_eq!((read("dated").id.as_str(), all.id_of_package("dated")), ("org.dated.one", Some("org.dated.one")));
        // Whichever of them it is, the page and the lists go by the highest age in it.
        let age = read("civ").min_age;
        assert!(age.is_some_and(|age| age > 0), "{age:?}");
        assert_eq!(all.facts_of_package("civ").min_age, age);
        assert_eq!(all.facts_of_package("civ").developer, "", "not the maker of what comes beside it");
        // Also where what comes beside it is the one that is not for children.
        assert_eq!((read("calm").id.as_str(), read("calm").min_age), ("org.calm.Calm", age));
        assert_eq!(all.facts_of_package("calm").min_age, age);
        let turned = [xml[3].clone(), xml[2].clone()].concat();
        let mut other_way = Components::default();
        other_way.add_xml(&turned);
        assert_eq!(other_way.facts_of_package("civ").min_age, age);

        // Ubuntu's list, and that of its updates: the newer, whichever is read first.
        let newer = DEBIAN.replace("version: '2.0'", "version: '2.1'").replace("1748736000", "1758736000");
        for (first, second) in [(DEBIAN, newer.as_str()), (newer.as_str(), DEBIAN)] {
            std::fs::write(dir.join("a.yml"), first).unwrap();
            std::fs::write(dir.join("b.yml"), second).unwrap();
            assert_eq!(read("kettle").versions[0].version, "2.1");
        }
        // And lists as Debian writes them: the same app on the page as in `Components`, that
        // the package is named after, or that says far more of itself.
        let entry = |id: &str, package: &str, name: &str, more: &str| {
            format!("Type: desktop-application\nID: {id}\nPackage: {package}\nName:\n  C: {name}\nSummary:\n  C: Does it\n{more}")
        };
        let much = format!("Description:\n  C: <p>{}</p>\n", "Much to say of itself. ".repeat(40));
        let dated = "Releases:\n- version: '9'\n  unix-timestamp: 1758736000\n";
        let start = "---\nFile: DEP-11\nVersion: '1.0'".to_string();
        let list = [
            start,
            entry("org.pots.Helper", "teapot", "Pot helper", &much),
            entry("org.pots.Main", "teapot", "Teapot", ""),
            entry("org.cups.Printer", "cups-demo", "Printer", dated),
            entry("org.cups.Showcase", "cups-demo", "Showcase", &much),
        ];
        std::fs::write(dir.join("c.yml"), list.join("\n---\n")).unwrap();
        let all = Components::load(std::slice::from_ref(&dir));
        for (package, id) in [("teapot", "org.pots.Main"), ("cups-demo", "org.cups.Showcase")] {
            assert_eq!((read(package).id.as_str(), all.id_of_package(package)), (id, Some(id)), "{package}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pictures_come_from_the_distribution_or_github_and_nowhere_else() {
        let shot = |url: &str| format!("<screenshot><image type=\"source\">{url}</image></screenshot>");
        let all = [
            "https://media.example.org/arch/a.png",
            "https://media.example.org.evil.example/a.png",
            "https://i.imgur.com/b.png",
            "https://raw.githubusercontent.com/o/r/HEAD/c.png",
        ]
        .map(shot)
        .concat();
        let entry = format!("type=\"desktop\"><id>a.b.C</id><name>C</name><screenshots>{all}</screenshots>");
        let app = component::Component::read(&entry, "en").unwrap();
        assert_eq!(app.screenshots.len(), 4);
        let kept = near(app.clone(), "https://media.example.org/arch").screenshots;
        assert_eq!(kept, ["https://media.example.org/arch/a.png", "https://raw.githubusercontent.com/o/r/HEAD/c.png"]);
        assert_eq!(near(app, "").screenshots, ["https://raw.githubusercontent.com/o/r/HEAD/c.png"], "none of its own");

        // So it is on every way to an app's page: from either kind of list, and its own file.
        let dir = std::env::temp_dir().join(format!("crumpet-near-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let xml = format!("<component {}</component>", entry.replace("<name>", "<pkgname>c</pkgname><name>"));
        std::fs::write(
            dir.join("a.xml"),
            format!("<components media_baseurl=\"https://media.example.org/arch\">{xml}</components>"),
        )
        .unwrap();
        let shots = |package: &str| entry_of_package(std::slice::from_ref(&dir), package, "en").unwrap().screenshots;
        assert_eq!(shots("c"), kept);
        assert_eq!(entry_of_metainfo(&xml, "en").unwrap().screenshots, kept[1..]);
        std::fs::write(
            dir.join("b.yml"),
            DEBIAN.replace("url: org/kettle/shot@1248.png", "url: https://i.imgur.com/b.png"),
        )
        .unwrap();
        assert!(shots("kettle").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_brazilian_reads_brazils_portuguese() {
        let own = "<component type=\"desktop\"><id>a.b.C</id><name>C</name><description>\
            <p>File</p><p xml:lang=\"pt\">Ficheiro</p><p xml:lang=\"pt_BR\">Arquivo</p></description></component>";
        let words = |language: &str| entry_of_metainfo(own, language).unwrap().description;
        assert_eq!(
            (words("pt").as_str(), words("pt-BR").as_str(), words("pt-PT").as_str()),
            ("Arquivo", "Arquivo", "Ficheiro")
        );
        assert_eq!(entry_of_metainfo(&own.replace("pt_BR", "xx"), "pt").unwrap().description, "Ficheiro");
    }

    #[test]
    fn an_apps_own_file_has_each_paragraph_in_every_language() {
        let own = r#"<?xml version="1.0"?><component type="desktop-application"><id>org.example.Kettle</id>
  <name>Kettle</name><name xml:lang="de">Kessel</name>
  <description>
    <p>Boils water.</p><p xml:lang="de">Kocht Wasser.</p><p xml:lang="fr">Fait bouillir.</p>
    <p>It can:</p>
    <ul><li>Steep</li><li xml:lang="de">Ziehen</li><li>Pour</li></ul>
  </description></component>"#;
        let words = |language: &str| {
            let text = entry_of_metainfo(own, language).unwrap().description;
            text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(words("en"), "Boils water It can Steep Pour");
        assert_eq!(words("de"), "Kocht Wasser It can Ziehen Pour", "what nobody translated stays as it is");
    }

    #[test]
    fn catalogs_are_read_from_disk_packed_or_not() {
        let dir = std::env::temp_dir().join(format!("bilby-appstream-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("xml")).unwrap();
        std::fs::create_dir_all(dir.join("yaml")).unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, XML.as_bytes()).unwrap();
        std::fs::write(dir.join("xml").join("extra.xml.gz"), gz.finish().unwrap()).unwrap();
        std::fs::write(dir.join("yaml").join("main_Components-amd64.yml"), YAML).unwrap();
        std::fs::write(dir.join("yaml").join("junk.gz"), [0x1f, 0x8b, 0, 1, 2]).unwrap();
        let c = Components::load(&[dir.join("xml"), dir.join("yaml"), dir.join("missing")]);
        assert_eq!(c.id_of_package("firefox"), Some("org.mozilla.firefox"));
        assert_eq!(c.id_of_package("gnome-calculator"), Some("org.gnome.Calculator"));
        assert!(Components::load(&[dir.join("missing")]).is_empty());
    }
}
