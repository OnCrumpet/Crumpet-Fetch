//! Wikipedia: the opening lines of an app's article, in the person's language where
//! Wikipedia has an article in it, else in English.
//!
//! * `GET https://{language}.wikipedia.org/api/rest_v1/page/summary/{title}`: the
//!   article's opening as plain text (`extract`), and its address.
//!
//! The article is the one Wikidata's item links to (its sitelink), never one found by
//! searching for the name. Wikipedia's text is CC BY-SA 4.0: it is shown with a link
//! to the article, which credits its authors, and the licence's name and link. The
//! text is passed on as Wikipedia wrote it.
//!
//! [Run against en.wikipedia.org and de.wikipedia.org on 2026-12-13 for Hades and
//! Kodi.]

use super::wikidata::{language_code, Identity};
use super::{Credit, Matched, CC_BY_SA_4};
use crate::error::Result;
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A few lines about the app, and where they are from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub text: String,
    /// The article's title, as Wikipedia gives it.
    pub title: String,
    /// The language it is in (`de`): English where the person's has no article.
    pub language: String,
    pub credit: Credit,
}

#[derive(Deserialize)]
struct Summary {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    extract: String,
    #[serde(default)]
    content_urls: Option<Urls>,
}

#[derive(Deserialize)]
struct Urls {
    desktop: Option<Page>,
}

#[derive(Deserialize)]
struct Page {
    page: Option<String>,
}

/// The opening of the article the item links to.
pub fn about(http: &dyn Http, identity: &Identity, language: &str) -> Result<Option<About>> {
    opening(http, &identity.wikipedia, language)
}

/// The same from the articles by language, for an item that is no app.
pub(crate) fn opening(http: &dyn Http, articles: &BTreeMap<String, String>, language: &str) -> Result<Option<About>> {
    let language = language_code(language);
    let Some((code, title)) = [language.as_str(), "en"]
        .iter()
        .find_map(|code| articles.get(*code).map(|title| (code.to_string(), title.clone())))
    else {
        return Ok(None);
    };
    let url = format!("https://{code}.wikipedia.org/api/rest_v1/page/summary/{}", url_encode(&title.replace(' ', "_")));
    let summary: Summary = serde_json::from_str(&super::get(http, &url)?)?;
    // A page listing several things of the name is not about this one.
    let text = summary.extract.trim().to_string();
    if summary.kind == "disambiguation" || text.is_empty() {
        return Ok(None);
    }
    let page = summary
        .content_urls
        .and_then(|urls| urls.desktop?.page)
        .filter(|page| page.starts_with(&format!("https://{code}.wikipedia.org/")))
        .unwrap_or_else(|| format!("https://{code}.wikipedia.org/wiki/{}", url_encode(&title.replace(' ', "_"))));
    Ok(Some(About {
        text,
        title: if summary.title.is_empty() { title } else { summary.title },
        language: code,
        credit: Credit::new("Wikipedia", page, CC_BY_SA_4, Matched::Wikidata),
    }))
}
