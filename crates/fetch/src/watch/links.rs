//! Opening a title at a service: its own page there where Wikidata has the id for it, else
//! the service's search for its name, else the service's front page.
//!
//! The Streaming Availability API has the address with each offer ([`Offer::url`]). Without
//! a key Wikidata has it for many (33,000 of Netflix's titles, 53,000 of Apple's movies),
//! under CC0. [Counted on 2026-12-29. Prime Video had 3,800, Disney+ 2,900, Hulu 3,300 and
//! HBO Max 730, so theirs are often searched for.]

use super::services::{known_by, Free, Known, WHOLE_FILM};
use super::{Details, Ids, Kind, Offer};
use crate::error::Result;
use crate::http::{url_encode, Http};
use crate::meta::wikidata::{statements, strings, value_of};
use serde_json::Value;
use std::collections::BTreeMap;

/// Where an address leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leads {
    /// To the title itself.
    Title,
    /// To the service's search for it.
    Search,
    /// To the service's front page, where the person looks for it.
    Front,
    /// To the list of who has it, for a service whose own site is not known here.
    List,
}

/// What to open, and what will be there: a client's button says so ("Open in Netflix",
/// "Search on Netflix").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    pub url: String,
    pub leads: Leads,
}

/// A title's own pages, by the service's id.
pub type Pages = BTreeMap<String, String>;

/// The title's own page at each service Wikidata has it for. Empty where the title has no
/// item there.
pub fn pages(http: &dyn Http, ids: &Ids, kind: Kind) -> Result<Pages> {
    Ok(super::open::entity(http, ids, kind, "en")?.map(|entity| read(&entity, kind)).unwrap_or_default())
    // (not shown)
}

/// The same from the item itself.
pub(super) fn read(entity: &Value, kind: Kind) -> Pages {
    let page = |known: &Known| {
        if let Some(free) = known.free {
            return free_page(entity, kind, free);
        }
        known.exact.iter().filter(|(_, only, _)| only.is_none_or(|only| only == kind)).find_map(|(property, _, at)| {
            // Where there are several and nothing says which, none: another country's or
            // another cut's page is not this title's.
            let ids = strings(entity, property);
            let [id] = ids.as_slice() else { return None };
            fits(known.id, id).then(|| at.replace("{}", id))
        })
    };
    super::services::KNOWN.iter().filter_map(|known| Some((known.id.to_string(), page(known)?))).collect()
}

/// Where a film that is free for everyone can be seen.
fn free_page(entity: &Value, kind: Kind, free: Free) -> Option<String> {
    if kind != Kind::Movie {
        return None;
    }
    match free {
        // Its file's own page, which has a player, the licence and who made it.
        Free::Commons => whole_film(entity).map(|file| super::open::page_at_commons(&file)),
        Free::These(films, at) => {
            let item = entity.get("id")?.as_str()?;
            films.iter().find(|(known, _)| *known == item).map(|(_, name)| at.replace("{}", name))
        }
    }
}

/// The name of the file at Wikimedia Commons that is all of a film. (Where there are
/// several, any is: they are cuts of the same.)
pub(super) fn whole_film(entity: &Value) -> Option<String> {
    let whole = |statement: &&Value| {
        let said = statement.pointer("/qualifiers/P3831").and_then(Value::as_array);
        said.into_iter().flatten().any(|role| role.pointer("/datavalue/value/id") == Some(&WHOLE_FILM.into()))
    };
    let file = value_of(statements(entity, "P10").into_iter().find(whole)?)?.as_str()?;
    Some(file.to_string()).filter(|file| !file.is_empty())
}

/// Anyone can write in Wikidata, so an id is only ever a part of a path. HBO Max's old ones
/// (`feature/urn:hbo:…`) are of the service before it was renamed, and lead nowhere now.
fn fits(service: &str, id: &str) -> bool {
    let plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    };
    if id.len() > 120 {
        return false;
    }
    match service {
        "hbo-max" => id.split_once('/').is_some_and(|(kind, rest)| matches!(kind, "movie" | "show") && plain(rest)),
        _ => plain(id),
    }
}

/// How to open a title at one of the services that have it. `None` for a service that is not
/// known here, and whose address of the title was none to open.
pub fn way(offer: &Offer, details: &Details) -> Option<Way> {
    if let Some(url) = &offer.url {
        return Some(Way { url: url.clone(), leads: Leads::Title });
    }
    let service = offer.service.as_str();
    if let Some(url) = details.pages.get(service) {
        return Some(Way { url: url.clone(), leads: Leads::Title });
    }
    match known_by(service) {
        Some(Known { search: Some(search), .. }) => {
            let mut url = search.replace("{}", &url_encode(&details.title.name));
            // YouTube has a word for only movies in what is found, those it rents, sells
            // and shows for free: without it, trailers and clips come first.
            if service == "youtube" && details.title.id.kind == Kind::Movie {
                url.push_str("&sp=EgIQBA%253D%253D"); // (not shown)
            }
            Some(Way { url, leads: Leads::Search })
        }
        Some(known) => Some(Way { url: format!("https://{}/", known.front), leads: Leads::Front }),
        None => details.offers_page.clone().map(|url| Way { url, leads: Leads::List }),
    }
}
