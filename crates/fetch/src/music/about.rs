//! An artist's picture and a few lines about an artist or album, from Wikidata, Wikipedia
//! and Wikimedia Commons. The list says which Wikidata item each is, so nothing is looked
//! for by name.
//!
//! * The items: `api.php?action=wbgetentities`, up to 50 at once (`meta::wikidata`). The
//!   picture is its P18, the genres its P136.
//! * Who took a picture and what it may be used under: Commons'
//!   `api.php?action=query&prop=imageinfo&iiprop=url|extmetadata&titles=File:…`, up to 50 at
//!   once. A picture Commons does not say that of is not shown.
//! * The words: the opening of the item's Wikipedia article (`meta::wikipedia`).

use super::{Ask, Pages, HOUR};
use crate::error::Result;
use crate::http::{url_encode, CachedHttp, Http};
use crate::meta::wikidata;
use crate::meta::wikipedia::{self, About};
use crate::watch::Lent;
use serde_json::Value;
use std::collections::BTreeMap;

const COMMONS: &str = "https://commons.wikimedia.org/w/api.php";
/// Widths Commons keeps ready. [Read from its list on 2026-12-29.]
const WIDE: u32 = 500;

/// A picture that is free to use, and who to thank for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Portrait {
    pub url: String,
    /// Its page at Commons.
    pub page: String,
    /// Who made it, in plain words. Empty where nobody is named.
    pub by: String,
    /// `CC BY-SA 4.0`, and where that is written.
    pub licence: String,
    pub licence_url: String,
}

impl Portrait {
    /// What stands with it: "Jane Doe, CC BY-SA 4.0".
    pub fn credit(&self) -> String {
        [&self.by, &self.licence].into_iter().filter(|part| !part.is_empty()).cloned().collect::<Vec<_>>().join(", ")
    }
}

/// What is known of an artist or album besides the list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct More {
    pub portrait: Option<Portrait>,
    pub genres: Vec<String>,
    pub about: Option<About>,
}

fn kept<'a>(http: &'a dyn Http, ask: &Ask) -> CachedHttp<Lent<'a>> {
    CachedHttp::new(Lent(http), ask.cache.clone(), 14 * 24 * HOUR)
}

/// The pictures of these artists, by their Wikidata items ([`Pages::wikidata`]). One without
/// a picture is not in the answer. Asks twice for each fifty.
pub fn portraits(http: &dyn Http, ask: &Ask, items: &[String]) -> Result<BTreeMap<String, Portrait>> {
    let kept = kept(http, ask);
    let mut found = BTreeMap::new();
    for items in items.chunks(50) {
        // (Its place in the list decides who is asked about together, not the language.)
        let entities = wikidata::entities(&kept, items, "en")?;
        let files: BTreeMap<String, String> =
            entities.iter().filter_map(|entity| Some((id_of(entity)?, file_of(entity)?))).collect();
        let pictures = pictures(&kept, files.values())?;
        found.extend(files.into_iter().filter_map(|(item, file)| Some((item, pictures.get(&file)?.clone()))));
    }
    Ok(found)
}

/// An artist's page: a picture, genres and the opening of the article.
pub fn artist(http: &dyn Http, ask: &Ask, pages: &Pages) -> Result<More> {
    more(http, ask, pages, true)
}

/// An album's page: the same without a picture. (What few albums have there is of the
/// cover, or of the band.)
pub fn album(http: &dyn Http, ask: &Ask, pages: &Pages) -> Result<More> {
    more(http, ask, pages, false)
}

fn more(http: &dyn Http, ask: &Ask, pages: &Pages, pictured: bool) -> Result<More> {
    let Some(item) = pages.wikidata() else { return Ok(More::default()) };
    let kept = kept(http, ask);
    let language = wikidata::language_code(&ask.language);
    let Some(entity) = wikidata::entities(&kept, &[item], &language)?.into_iter().next() else {
        return Ok(More::default());
    };
    // Each part on its own: one place that does not answer does not lose the rest.
    let portrait = file_of(&entity).filter(|_| pictured).and_then(|file| {
        let mut pictures = pictures(&kept, std::iter::once(&file)).ok()?;
        pictures.remove(&file)
    });
    let wanted: Vec<String> = wikidata::items(&entity, "P136").into_iter().take(6).collect(); // (not shown)
    let mut names = wikidata::labels(&kept, &wanted, &language).unwrap_or_default();
    let genres = wanted.iter().filter_map(|genre| names.remove(genre)).collect();
    let articles: BTreeMap<String, String> = [language.as_str(), "en"]
        .iter()
        .filter_map(|code| {
            let title = entity.pointer(&format!("/sitelinks/{code}wiki/title"))?.as_str()?;
            Some((code.to_string(), title.to_string()))
        })
        .collect();
    let about = wikipedia::opening(&kept, &articles, &language).unwrap_or_default();
    Ok(More { portrait, genres, about })
}

fn id_of(entity: &Value) -> Option<String> {
    Some(entity.get("id")?.as_str()?.to_string())
}

fn file_of(entity: &Value) -> Option<String> {
    wikidata::strings(entity, "P18").into_iter().next().filter(|file| !file.contains(['|', '#']))
    // (not shown)
}

/// What Commons says of these files, by their names.
fn pictures<'a>(http: &dyn Http, files: impl Iterator<Item = &'a String>) -> Result<BTreeMap<String, Portrait>> {
    let titles: Vec<String> = files.map(|file| format!("File:{file}")).collect(); // (not shown)
    if titles.is_empty() {
        return Ok(BTreeMap::new());
    }
    let url = format!(
        "{COMMONS}?action=query&prop=imageinfo&iiprop=url%7Cextmetadata&iiurlwidth={WIDE}\
         &iiextmetadatafilter=Artist%7CLicenseShortName%7CLicenseUrl&titles={}&format=json&formatversion=2",
        url_encode(&titles.join("|"))
    );
    let answer: Value = serde_json::from_str(&http.get(&url)?)?;
    let pages = answer.pointer("/query/pages").and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(pages
        .iter()
        .filter_map(|page| {
            let file = page.get("title")?.as_str()?.strip_prefix("File:")?;
            Some((file.to_string(), portrait(page.pointer("/imageinfo/0")?)?))
        })
        .collect())
}

/// Whether a picture is on one of Wikimedia's own machines. (It moves them about: small ones
/// came from `upload.wikimedia.org` for years, and from `thumb.wikimedia.org` on 2026-12-30.)
fn is_wikimedias(url: &str) -> bool {
    let host = url.strip_prefix("https://").and_then(|rest| rest.split(['/', '?', '#']).next());
    host.is_some_and(|host| host.ends_with(".wikimedia.org") && !host.contains(['@', ':', '\\']))
}

fn portrait(info: &Value) -> Option<Portrait> {
    let said = |name: &str| {
        let text = info.pointer(&format!("/extmetadata/{name}/value")).and_then(Value::as_str).unwrap_or_default();
        crate::source::flathub::strip_html(text).split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let address = |name: &str| info.get(name)?.as_str().map(str::to_string);
    let licence = said("LicenseShortName");
    Some(Portrait {
        url: address("thumburl").filter(|url| is_wikimedias(url))?,
        page: address("descriptionurl").filter(|url| url.starts_with("https://commons.wikimedia.org/"))?,
        by: said("Artist"),
        licence: Some(licence).filter(|licence| !licence.is_empty())?,
        licence_url: Some(said("LicenseUrl")).filter(|url| url.starts_with("https://")).unwrap_or_default(),
    })
}
