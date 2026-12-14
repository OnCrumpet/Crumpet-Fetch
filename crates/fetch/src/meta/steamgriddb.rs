//! SteamGridDB: pictures people made for games (an upright poster, a wide hero, the
//! logo on its own, an icon), for a game whose store has none of its own.
//!
//! * `GET https://www.steamgriddb.com/api/v2/{grids|heroes|logos|icons}/game/{id}`, by
//!   SteamGridDB's own id (which Wikidata names), else
//!   `…/{grids|heroes|logos|icons}/steam/{app id}`. SteamGridDB has no way in by a GOG
//!   id, so a GOG game is found through Wikidata or not at all.
//!
//! It answers only with a key, which each person makes for themselves in their
//! SteamGridDB preferences; Crumpet has none to ship, and SteamGridDB's terms are for
//! personal, non-commercial use, which a person's own key is. Without one it is never
//! asked. The key goes in the `Authorization` header (`Http::get_signed`), never kept
//! with the answer. Each picture is credited to whoever uploaded it, as SteamGridDB
//! names them; pictures that are marked not safe for work, as humour or as possibly
//! setting off seizures are asked to be left out.
//!
//! [Written from SteamGridDB's published API description (v2.10.0). Not run against
//! the real service: no key was at hand.]

use super::{Credit, Ids, Licence, Matched};
use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};

pub const API: &str = "https://www.steamgriddb.com/api/v2";
const TERMS: Licence = Licence { name: "SteamGridDB's terms", link: "https://www.steamgriddb.com/terms" };

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Art {
    /// Upright, 600 by 900, as a library shows a game.
    pub poster: Option<Picture>,
    /// Wide, for the top of its page.
    pub hero: Option<Picture>,
    /// Its name drawn as a logo, to lay over the hero.
    pub logo: Option<Picture>,
    pub icon: Option<Picture>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub url: String,
    /// A smaller copy, where there is one.
    pub thumb: String,
    /// Whose it is: their name, and SteamGridDB's page of it.
    pub credit: Credit,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    data: Vec<Image>,
}

#[derive(Deserialize)]
struct Image {
    id: u64,
    url: String,
    #[serde(default)]
    thumb: String,
    #[serde(default)]
    author: Option<Author>,
}

#[derive(Deserialize)]
struct Author {
    #[serde(default)]
    name: String,
}

/// The kinds asked for: SteamGridDB's name for each, what to ask of it, and the name of
/// its page.
const KINDS: [(&str, &str, &str); 4] =
    [("grids", "&dimensions=600x900", "grid"), ("heroes", "", "hero"), ("logos", "", "logo"), ("icons", "", "icon")];

/// The best-liked picture of each kind, or `None` where SteamGridDB has none of any.
pub fn art(http: &dyn Http, ids: &Ids, key: &str) -> Result<Option<Art>> {
    let key = key.trim();
    if key.is_empty() || key.contains(char::is_whitespace) {
        return Ok(None);
    }
    let (place, game, matched) = match (&ids.steamgriddb, &ids.steam) {
        (Some((id, matched)), _) => ("game", id, *matched),
        (None, Some((id, matched))) => ("steam", id, *matched),
        _ => return Ok(None),
    };
    if !game.chars().all(|c| c.is_ascii_digit()) {
        return Ok(None);
    }
    let mut art = Art::default();
    for (kind, extra, page) in KINDS {
        let url = format!("{API}/{kind}/{place}/{game}?nsfw=false&humor=false&epilepsy=false{extra}");
        if super::waiting(http, &url) {
            return Err(Error::RateLimited { source: "SteamGridDB", hint: String::new() });
            // (not shown)
        }
        // Not found: the game is not there, or has none of this kind.
        let bearer = format!("Bearer {key}"); // (not shown)
        let picture = match http.get_signed(&url, &bearer) {
            // (not shown)
            Ok(text) => read(&text, page, matched),
            Err(Error::Status { code: 404, .. } | Error::NotFound(_)) => None,
            Err(e) => return Err(e),
        };
        match kind {
            "grids" => art.poster = picture,
            "heroes" => art.hero = picture,
            "logos" => art.logo = picture,
            _ => art.icon = picture,
        }
    }
    let none = art.poster.is_none() && art.hero.is_none() && art.logo.is_none() && art.icon.is_none();
    Ok((!none).then_some(art))
}

/// The first picture of an answer (SteamGridDB lists the best-liked first).
pub fn read(text: &str, page: &str, matched: Matched) -> Option<Picture> {
    let answer: Answer = serde_json::from_str(text).ok()?;
    if !answer.success {
        return None;
    }
    let image = answer.data.into_iter().find(|image| image.url.starts_with("https://"))?;
    let mut credit =
        Credit::new("SteamGridDB", format!("https://www.steamgriddb.com/{page}/{}", image.id), TERMS, matched);
    credit.by = image.author.map(|author| author.name.trim().to_string()).unwrap_or_default();
    Some(Picture {
        thumb: Some(image.thumb).filter(|thumb| thumb.starts_with("https://")).unwrap_or_default(),
        url: image.url,
        credit,
    })
}
