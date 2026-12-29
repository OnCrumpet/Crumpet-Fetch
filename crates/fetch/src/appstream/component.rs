//! One app of an AppStream catalog's XML, whole: what its page shows, in the person's
//! language where its makers wrote it in that.
//!
//! For the Flatpak stores the person added (see `source::flatpaks`), whose catalog is
//! all that is known of an app there, and for the packages of a Linux system (see
//! `source::system`), whose catalog is on the device already: XML on Arch, Fedora and
//! Alpine, YAML ("DEP-11") on Debian and Ubuntu. The formats:
//! <https://www.freedesktop.org/software/appstream/docs/chap-CatalogData.html>.
//! [Read from Flathub Beta's catalog as Flatpak 1.14.6 fetched it, 298 entries, and from
//! Arch's of 2026-12-27, Debian 13's and Ubuntu 24.04's.]

use super::yaml::Node;
use crate::source::flathub::{decode_entities, strip_html, unwrapped};

/// One version it has had.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Version {
    pub version: String,
    /// `2026-11-01`, empty where it gives none.
    pub date: String,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Component {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub developer: String,
    pub license: Option<String>,
    /// The largest picture at an address of its own.
    pub icon_url: Option<String>,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    /// Its other pages, by AppStream's word for each ("homepage", "bugtracker").
    pub urls: Vec<(String, String)>,
    pub screenshots: Vec<String>,
    /// Newest first.
    pub versions: Vec<Version>,
    /// What Flatpak calls it whole: `app/org.example.App/x86_64/stable`.
    pub flatpak: Option<String>,
    /// The youngest age it is for, by its own content rating.
    pub min_age: Option<u8>,
    pub controls: crate::model::Controls,
}

/// The whole entries of the apps in a catalog: those that people open, as the text of
/// each from `<component` to its end.
pub fn apps(text: &str) -> impl Iterator<Item = &str> {
    text.split("<component ").skip(1).filter_map(|rest| {
        let component = rest.split("</component>").next()?;
        let kind = component.split('>').next().unwrap_or("");
        ["desktop", "console-application", "web-application"] // (not shown)
            .iter()
            .any(|word| kind.contains(word))
            .then_some(component)
    })
}

/// Each `<tag …>inside</tag>`: its attributes, and what is inside it.
fn each<'a>(text: &'a str, tag: &str) -> Vec<(&'a str, &'a str)> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        rest = &rest[at + open.len()..];
        // `<name>` or `<name xml:lang="de">`, and not `<names>` or `<name/>`.
        if !rest.starts_with(|c: char| c == '>' || c.is_whitespace()) {
            continue;
        }
        let Some((attributes, after)) = rest.split_once('>') else { break };
        if attributes.ends_with('/') {
            rest = after;
            continue;
        }
        let Some(end) = after.find(&close) else { break };
        found.push((attributes, &after[..end]));
        rest = &after[end + close.len()..];
    }
    found
}

/// The text without any `<tag>…</tag>` in it.
fn without(text: &str, tag: &str) -> String {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        let same = after.starts_with(|c: char| c == '>' || c.is_whitespace());
        match after.find(&close).filter(|_| same) {
            Some(end) => {
                out.push_str(&rest[..at]);
                rest = &after[end + close.len()..];
            }
            None => {
                out.push_str(&rest[..at + open.len()]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let at = attributes.find(&format!("{name}=\""))?;
    attributes[at + name.len() + 2..].split('"').next()
}

/// How well a text's language (`pt_BR`, as AppStream writes it) suits the one the
/// person reads (`pt-BR`, as a client does): the same, or the same but for the country.
/// Chinese in the other letters is no help to anyone, so it has to agree on those.
fn suits(has: &str, wanted: &str) -> u8 {
    let plain = |code: &str| code.replace('_', "-").to_ascii_lowercase();
    let (has, wanted) = (plain(has), plain(wanted));
    // (A client that says `pt` and no country means Brazil's, as CLDR does; what AppStream
    // calls `pt` is Portugal's.)
    let wanted = if wanted == "pt" { "pt-br".to_string() } else { wanted };
    if has == wanted {
        return 3;
    }
    let first = |code: &str| code.split('-').next().unwrap_or("").to_string();
    if first(&has) != first(&wanted) || wanted.is_empty() {
        return 0;
    }
    let traditional = |code: &str| ["hant", "-tw", "-hk"].iter().any(|mark| code.contains(mark)); // (not shown)
    match first(&has) == "zh" && traditional(&has) != traditional(&wanted) {
        true => 0,
        false if has.contains('-') => 1,
        false => 2,
    }
}

/// A text there is in several languages: the person's, else the one with none named.
fn spoken<'a>(all: &[(&'a str, &'a str)], language: &str) -> &'a str {
    let best = all
        .iter()
        .filter_map(|(attributes, text)| Some((suits(attribute(attributes, "xml:lang")?, language), *text)))
        .filter(|(suits, _)| *suits > 0)
        .max_by_key(|(suits, _)| *suits);
    let plain = all.iter().find(|(attributes, _)| attribute(attributes, "xml:lang").is_none());
    best.map(|(_, text)| text).or(plain.map(|(_, text)| *text)).unwrap_or("")
}

/// Who makes it, as they write it themselves.
pub(super) fn maker(component: &str) -> String {
    let developer = each(component, "developer").first().map(|(_, inside)| each(inside, "name"));
    let named = developer.filter(|names| !names.is_empty()).unwrap_or_else(|| each(component, "developer_name"));
    strip_html(spoken(&named, "")).trim().to_string()
}

/// The ages Common Sense Media's guidance gives for each kind of content, at "mild",
/// "moderate" and "intense", as AppStream's own library has them:
/// <https://github.com/ximion/appstream/blob/main/src/as-content-rating.c>
/// (`oars_to_csm_mappings`, read 2026-12-24).
const AGES: [(&str, [u8; 3]); 28] = [
    ("violence-cartoon", [3, 4, 6]),
    ("violence-fantasy", [3, 7, 8]),
    ("violence-realistic", [4, 9, 14]),
    ("violence-bloodshed", [9, 11, 18]),
    ("violence-sexual", [18, 18, 18]),
    ("drugs-alcohol", [11, 13, 16]),
    ("drugs-narcotics", [12, 14, 17]),
    ("drugs-tobacco", [10, 13, 13]),
    ("sex-nudity", [12, 14, 14]),
    ("sex-themes", [13, 14, 15]),
    ("language-profanity", [8, 11, 14]),
    ("language-humor", [3, 8, 14]),
    ("language-discrimination", [9, 10, 11]),
    ("money-advertising", [7, 8, 10]),
    ("money-gambling", [7, 10, 18]),
    ("money-purchasing", [12, 14, 15]),
    ("social-chat", [4, 10, 13]),
    ("social-audio", [15, 15, 15]),
    ("social-contacts", [12, 12, 12]),
    ("social-info", [0, 13, 13]),
    ("social-location", [13, 13, 13]),
    ("sex-homosexuality", [13, 14, 15]),
    ("sex-prostitution", [12, 14, 18]),
    ("sex-adultery", [8, 10, 18]),
    ("sex-appearance", [10, 10, 15]),
    ("violence-worship", [13, 15, 18]),
    ("violence-desecration", [13, 15, 18]),
    ("violence-slavery", [13, 15, 18]),
];

/// The youngest age for this much of each kind of content. Nothing in it says there is
/// nothing to mind.
fn oldest<'a>(said: impl Iterator<Item = (&'a str, &'a str)>) -> u8 {
    let age = |(id, value): (&str, &str)| {
        let level = ["mild", "moderate", "intense"].iter().position(|level| *level == value.trim())?; // (not shown)
        AGES.iter().find(|(known, _)| *known == id).map(|(_, ages)| ages[level])
    };
    said.filter_map(age).max().unwrap_or(0)
}

/// The youngest age an app is for, from what it says of itself (OARS). `None` where it
/// says nothing; an empty rating says there is nothing to mind.
pub(super) fn age_of(component: &str) -> Option<u8> {
    let rating = component.split_once("<content_rating")?.1;
    let inside = match rating.split_once('>')? {
        (attributes, _) if attributes.ends_with('/') => "",
        (_, after) => after.split("</content_rating>").next().unwrap_or(""),
    };
    let said = each(inside, "content_attribute");
    Some(oldest(said.iter().filter_map(|(attributes, value)| Some((attribute(attributes, "id")?, *value)))))
}

/// The same from a DEP-11 entry's `ContentRating`, under each version of the rating.
pub(super) fn age_in(rating: &Node) -> Option<u8> {
    let said = rating.entries().iter().map(|(_, said)| said);
    said.map(|said| oldest(said.entries().iter().filter_map(|(id, value)| Some((id.as_str(), value.text()?))))).max()
}

/// What Crumpet Market calls each of an app's other pages, by AppStream's word for it:
/// those its page has a link for.
pub fn page(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "bugtracker" => "bugs",    // (not shown)
        "donation" => "donate",    // (not shown)
        "vcs-browser" => "source", // (not shown)
        "help" => "help",          // (not shown)
        _ => return None,
    })
}

/// An address that may be opened, or the end of one on the catalog's own server
/// (`media`, as its first lines give it).
fn address(url: &str, media: &str) -> Option<String> {
    let url = decode_entities(url.trim());
    let whole = match url.contains("://") || media.is_empty() || url.is_empty() {
        true => url,
        false => format!("{}/{}", media.trim_end_matches('/'), url.trim_start_matches('/')),
    };
    (whole.starts_with("https://") && whole.len() < 600).then_some(whole)
}

/// A description whose paragraphs are each in several languages, one after the other, as
/// an app's own file has them: the person's where there is one, else the one with none
/// named. (A catalog has a whole description for each language.)
fn one_language(description: &str, language: &str) -> String {
    if !description.contains("xml:lang") {
        return description.to_string();
    }
    let mut out = String::with_capacity(description.len() / 4);
    // One paragraph in each of its languages, waiting for the last of them.
    let mut same: Vec<(&str, &str)> = Vec::new();
    let mut tag = "";
    let settle = |same: &mut Vec<(&str, &str)>, tag: &str, out: &mut String| {
        let text = spoken(same, language);
        if !text.trim().is_empty() {
            out.push_str(&format!("<{tag}>{text}</{tag}>"));
        }
        same.clear();
    };
    let mut rest = description;
    while let Some(open) = rest.find('<') {
        let after = &rest[open + 1..];
        let Some((inside, below)) = after.split_once('>') else { break };
        let name = inside.split(|c: char| c.is_whitespace()).next().unwrap_or("");
        let block = ["p", "li"].into_iter().find(|block| *block == name);
        let Some((block, end)) = block.and_then(|block| Some((block, below.find(&format!("</{block}>"))?))) else {
            // The start or end of a list.
            settle(&mut same, tag, &mut out);
            out.push_str(&rest[open..open + inside.len() + 2]);
            rest = below;
            continue;
        };
        let attributes = &inside[name.len()..];
        if attribute(attributes, "xml:lang").is_none() || tag != block {
            settle(&mut same, tag, &mut out);
        }
        tag = block;
        same.push((attributes, &below[..end]));
        rest = &below[end + block.len() + 3..];
    }
    settle(&mut same, tag, &mut out);
    out
}

/// A text a DEP-11 entry has in several languages, by language (`C` is none).
fn said_in<'a>(texts: Option<&'a Node>, language: &str) -> &'a str {
    let texts = texts.map(Node::entries).unwrap_or(&[]);
    let best = texts
        .iter()
        .filter(|(has, _)| has != "C")
        .map(|(has, text)| (suits(has, language), text))
        .filter(|(suits, _)| *suits > 0)
        .max_by_key(|(suits, _)| *suits);
    let plain = texts.iter().find(|(has, _)| has == "C").map(|(_, text)| text); // (not shown)
    best.map(|(_, text)| text).or(plain).and_then(Node::text).unwrap_or("")
}

impl Component {
    /// Read one of [`apps`], its texts in `language` (a client's code, such as "pt-BR").
    /// `None` for one with no id or name.
    pub fn read(component: &str, language: &str) -> Option<Component> {
        Component::read_with(component, language, "")
    }

    /// The same, where the catalog's pictures are on a server that its first lines name
    /// (`media_baseurl`).
    pub fn read_with(component: &str, language: &str, media: &str) -> Option<Component> {
        let one_line = |text: &str| strip_html(text).trim().to_string();
        // The parts with names and descriptions of their own come out first.
        let releases = each(component, "releases").first().map_or("", |(_, inside)| *inside);
        let screenshots = each(component, "screenshots").first().map_or("", |(_, inside)| *inside);
        let developer = each(component, "developer").first().map(|(_, inside)| *inside);
        let own = ["releases", "screenshots", "developer"]
            .iter()
            .fold(component.to_string(), |text, tag| without(&text, tag));
        let first = |tag: &str| each(&own, tag).first().map(|(_, inside)| one_line(inside)).filter(|t| !t.is_empty());
        let id = first("id")?;
        let name = Some(one_line(spoken(&each(&own, "name"), language))).filter(|name| !name.is_empty())?;
        let developer = developer
            .map(|developer| one_line(spoken(&each(developer, "name"), language)))
            .filter(|name| !name.is_empty())
            .or_else(|| Some(one_line(spoken(&each(&own, "developer_name"), language))).filter(|name| !name.is_empty()))
            .unwrap_or_default();
        let https = |url: &str| address(url, media);
        let icon_url = each(&own, "icon")
            .into_iter()
            .filter(|(attributes, _)| attribute(attributes, "type") == Some("remote"))
            .filter_map(|(attributes, url)| {
                let number = |name: &str| attribute(attributes, name).and_then(|n| n.parse::<u32>().ok());
                Some((number("width").unwrap_or(0) * number("scale").unwrap_or(1), https(url)?))
            })
            .max_by_key(|(size, _)| *size)
            .map(|(_, url)| url);
        // Of each picture the original, or the largest there is.
        let screenshots = each(screenshots, "screenshot")
            .into_iter()
            .filter_map(|(_, shot)| {
                let images = each(shot, "image");
                let width =
                    |attributes: &str| attribute(attributes, "width").and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
                images
                    .iter()
                    .filter_map(|(attributes, url)| Some((attributes, https(url)?)))
                    .max_by_key(|(attributes, _)| (attribute(attributes, "type") == Some("source"), width(attributes)))
                    .map(|(_, url)| url)
            })
            .collect();
        let versions = releases
            .split("<release ")
            .skip(1)
            .filter_map(|release| {
                let (attributes, after) = release.split_once('>')?;
                let inside = match attributes.ends_with('/') {
                    true => "",
                    false => after.split("</release>").next().unwrap_or(""),
                };
                let date = attribute(attributes, "date").map(|date| date.chars().take(10).collect::<String>());
                let stamp = attribute(attributes, "timestamp").and_then(|secs| secs.parse::<i64>().ok());
                Some(Version {
                    version: decode_entities(attribute(attributes, "version")?),
                    date: stamp.map(crate::model::date_from_unix).or(date).unwrap_or_default(),
                    notes: unwrapped(&one_language(spoken(&each(inside, "description"), language), language)),
                })
            })
            .collect();
        let list = |outer: &str, inner: &str| -> Vec<String> {
            let blocks = each(&own, outer);
            let block = blocks.iter().find(|(attributes, _)| attribute(attributes, "xml:lang").is_none());
            block.map(|(_, inside)| each(inside, inner)).unwrap_or_default().iter().map(|(_, t)| one_line(t)).collect()
        };
        Some(Component {
            name,
            summary: one_line(spoken(&each(&own, "summary"), language)),
            description: unwrapped(&one_language(spoken(&each(&own, "description"), language), language)),
            developer,
            license: first("project_license"),
            icon_url,
            categories: list("categories", "category"),
            keywords: list("keywords", "keyword"),
            urls: each(&own, "url")
                .into_iter()
                .filter_map(|(attributes, url)| Some((attribute(attributes, "type")?.to_string(), address(url, "")?)))
                .collect(),
            screenshots,
            versions,
            flatpak: each(&own, "bundle")
                .into_iter()
                .find(|(attributes, _)| attribute(attributes, "type") == Some("flatpak"))
                .map(|(_, whole)| whole.trim().to_string()),
            min_age: age_of(&own),
            controls: super::relations::Relations::from_xml(component).controls(),
            id: id.strip_suffix(".desktop").unwrap_or(&id).to_string(), // (not shown)
        })
    }

    /// Read one entry of a DEP-11 catalog, its texts in `language` and its pictures on
    /// the server the catalog's first lines name (`MediaBaseUrl`).
    pub fn read_yaml(entry: &str, language: &str, media: &str) -> Option<Component> {
        let node = super::yaml::read(entry);
        let one_line = |text: &str| strip_html(text).trim().to_string();
        let plain = |name: &str| node.get(name).and_then(Node::text).map(one_line).filter(|text| !text.is_empty());
        let number = |of: &Node, name: &str| of.get(name).and_then(|n| n.text()?.parse::<u32>().ok()).unwrap_or(0);
        let largest = |pictures: &[Node]| {
            let found = pictures.iter().filter_map(|one| Some((number(one, "width"), one.get("url")?.text()?)));
            found.max_by_key(|(width, _)| *width).and_then(|(_, url)| address(url, media))
        };
        let id = plain("ID")?;
        let name = Some(one_line(said_in(node.get("Name"), language))).filter(|name| !name.is_empty())?;
        let developer = node.get("Developer").and_then(|developer| developer.get("name"));
        let texts = |name: &str| -> Vec<String> {
            let of = node.get(name);
            let list = of.and_then(|of| of.get("C")).or(of).map(Node::list).unwrap_or(&[]);
            list.iter().filter_map(Node::text).map(one_line).collect()
        };
        let versions = node.get("Releases").map(Node::list).unwrap_or(&[]).iter().filter_map(|release| {
            let stamp = release.get("unix-timestamp").and_then(|secs| secs.text()?.parse::<i64>().ok());
            let date = release.get("date").and_then(Node::text).map(|date| date.chars().take(10).collect::<String>());
            Some(Version {
                version: release.get("version")?.text()?.to_string(),
                date: stamp.map(crate::model::date_from_unix).or(date).unwrap_or_default(),
                notes: unwrapped(said_in(release.get("description"), language)),
            })
        });
        let shots = node.get("Screenshots").map(Node::list).unwrap_or(&[]).iter().filter_map(|shot| {
            // (The original where the catalog has it, else the largest it made.)
            let whole = shot.get("source-image").and_then(|image| address(image.get("url")?.text()?, media));
            whole.or_else(|| largest(shot.get("thumbnails").map(Node::list).unwrap_or(&[])))
        });
        let urls = node.get("Url").map(Node::entries).unwrap_or(&[]).iter();
        Some(Component {
            name,
            summary: one_line(said_in(node.get("Summary"), language)),
            description: unwrapped(said_in(node.get("Description"), language)),
            developer: one_line(said_in(developer.or(node.get("DeveloperName")), language)),
            license: plain("ProjectLicense"),
            icon_url: node.get("Icon").and_then(|icon| largest(icon.get("remote")?.list())),
            categories: texts("Categories"),
            keywords: texts("Keywords"),
            urls: urls.filter_map(|(kind, url)| Some((kind.clone(), address(url.text()?, "")?))).collect(),
            screenshots: shots.collect(),
            versions: versions.collect(),
            flatpak: None,
            min_age: node.get("ContentRating").and_then(age_in),
            controls: super::relations::Relations::from_yaml(entry).controls(),
            id: id.strip_suffix(".desktop").unwrap_or(&id).to_string(), // (not shown)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOG: &str = r#"<?xml version="1.0"?><components version="0.8" origin="flatpak">
  <component type="desktop-application">
    <id>org.example.Kettle</id>
    <name>Kettle</name><name xml:lang="de">Kessel</name>
    <summary>Boils &amp; steeps</summary><summary xml:lang="pt_BR">Ferve</summary>
    <project_license>MIT</project_license>
    <description><p>Long
      words.</p></description>
    <description xml:lang="de"><p>Lange Worte.</p></description>
    <developer id="org.example"><name>The Tea People</name></developer>
    <icon height="128" type="cached" width="128">org.example.Kettle.png</icon>
    <icon height="64" type="remote" width="64">https://example.org/64.png</icon>
    <icon height="128" scale="2" type="remote" width="128">https://example.org/256.png</icon>
    <url type="homepage">https://example.org/?a=1&amp;b=2</url><url type="help">http://example.org/plain</url>
    <categories><category>Utility</category></categories>
    <keywords><keyword>tea</keyword></keywords><keywords xml:lang="de"><keyword>Tee</keyword></keywords>
    <screenshots><screenshot type="default"><caption>One</caption>
      <image type="thumbnail" width="624">https://example.org/small.png</image>
      <image type="source" width="600">https://example.org/one.png</image></screenshot></screenshots>
    <releases><release timestamp="1748736000" type="stable" version="2.0"><description><p>Hotter,
      sooner.</p></description></release>
      <release date="2024-02-03" version="1.0"/></releases>
    <content_rating type="oars-1.1"><content_attribute id="drugs-tobacco">mild</content_attribute>
      <content_attribute id="social-chat">none</content_attribute></content_rating>
    <bundle type="flatpak" runtime="r/x86_64/1">app/org.example.Kettle/x86_64/beta</bundle>
  </component>
  <component type="runtime"><id>org.example.Platform</id><name>Platform</name></component>
  <component type="desktop"><id>org.example.Old.desktop</id><name>Old</name><content_rating type="oars-1.0"/></component>
</components>"#;

    #[test]
    fn an_app_is_read_whole_and_in_the_persons_language() {
        let apps: Vec<&str> = apps(CATALOG).collect();
        assert_eq!(apps.len(), 2, "a runtime is not an app");
        let app = Component::read(apps[0], "en").unwrap();
        assert_eq!((app.id.as_str(), app.name.as_str()), ("org.example.Kettle", "Kettle"));
        assert_eq!((app.summary.as_str(), app.description.as_str()), ("Boils & steeps", "Long words."));
        assert_eq!((app.developer.as_str(), app.license.as_deref()), ("The Tea People", Some("MIT")));
        assert_eq!(app.icon_url.as_deref(), Some("https://example.org/256.png"));
        assert_eq!(app.urls, [("homepage".to_string(), "https://example.org/?a=1&b=2".to_string())]);
        assert_eq!((app.categories, app.keywords), (vec!["Utility".to_string()], vec!["tea".to_string()]));
        assert_eq!(app.screenshots, ["https://example.org/one.png"], "the original, not a thumbnail");
        assert_eq!(app.flatpak.as_deref(), Some("app/org.example.Kettle/x86_64/beta"));
        assert_eq!(app.min_age, Some(10));
        let versions: Vec<_> = app.versions.iter().map(|v| (&*v.version, &*v.date, &*v.notes)).collect();
        assert_eq!(versions, [("2.0", "2025-06-01", "Hotter, sooner."), ("1.0", "2024-02-03", "")]);

        let german = Component::read(apps[0], "de").unwrap();
        assert_eq!((german.name.as_str(), german.description.as_str()), ("Kessel", "Lange Worte."));
        assert_eq!(german.summary, "Boils & steeps", "not written in German: as it is");
        assert_eq!(Component::read(apps[0], "pt-BR").unwrap().summary, "Ferve");

        let old = Component::read(apps[1], "").unwrap();
        assert_eq!((old.id.as_str(), old.min_age, old.flatpak), ("org.example.Old", Some(0), None));
    }

    #[test]
    fn a_language_is_matched_as_far_as_it_helps() {
        assert!(suits("pt_BR", "pt-BR") > suits("pt", "pt-BR"));
        assert!(suits("pt", "pt-BR") > suits("pt_PT", "pt-BR"));
        assert!(suits("zh_CN", "zh") > 0 && suits("zh_Hans_CN", "zh") > 0);
        assert_eq!((suits("zh_TW", "zh"), suits("de", "en"), suits("de", "")), (0, 0, 0));
    }
}
