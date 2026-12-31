//! Apps that Privacy Guides, a group of volunteers who write about privacy, recommends.
//!
//! The list comes with Crumpet Fetch (`data/privacy-guides.json`, made from their pages by
//! `scripts/privacyguides.py`; see `data/SOURCES.md`), so nobody is asked. An app is on it
//! by an id it has at a store, or by its name and website together. That one is not on it
//! says nothing: they pick a few of each kind.

use super::service::own_host;
use super::{domain, plain_name, Credit, Known, Matched, CC_BY_SA_4};
use crate::model::{AppId, SourceKind};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// Privacy Guides recommends it, on the page the credit links to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recommended {
    pub credit: Credit,
}

#[derive(Deserialize)]
struct Listed {
    name: String,
    page: String,
    website: String,
    ids: Vec<String>,
}

fn list() -> &'static [Listed] {
    static LIST: OnceLock<Vec<Listed>> = OnceLock::new();
    LIST.get_or_init(|| serde_json::from_str(include_str!("../../data/privacy-guides.json")).unwrap_or_default())
}

/// The app's ids as the list writes them: its own, and where its source is `checked`, those
/// its listing there names.
fn ids_of(known: &Known, checked: bool) -> Vec<String> {
    let mut ids = vec![known.app.to_lowercase()];
    if !checked {
        return ids;
    }
    ids.extend(known.flathub.as_ref().map(|id| format!("flathub:{id}").to_lowercase()));
    // An Android app has one name at F-Droid and at Google Play.
    ids.extend(
        known.fdroid.iter().flat_map(|id| [format!("fdroid:{id}"), format!("play:{id}")]).map(|id| id.to_lowercase()),
    );
    ids
}

/// The projects its code is in, as the list writes them. One can have several apps, not all
/// of them on the list (`github:ente/ente#locker`): with the app's name only.
fn projects_of(known: &Known, checked: bool) -> Vec<String> {
    let own = AppId::parse(&known.app).map(|id| id.of_whole_project().to_string());
    let named = known.github().filter(|_| checked).map(|project| format!("github:{project}"));
    own.into_iter().chain(named).map(|id| id.to_lowercase()).collect()
}

/// The sources where somebody other than who put an app there reads what its listing says
/// before it is taken in. Everywhere else a name, a website and the address of the code are
/// only its own word: anyone may call a project "Signal" and give signal.org as its website.
const CHECKED: [SourceKind; 4] = [SourceKind::Flathub, SourceKind::FDroid, SourceKind::Winget, SourceKind::Homebrew];

pub fn of(known: &Known) -> Option<Recommended> {
    let checked = AppId::parse(&known.app).is_some_and(|id| CHECKED.contains(&id.source));
    let (ids, projects) = (ids_of(known, checked), projects_of(known, checked));
    let name = plain_name(&known.name);
    let among = |one: &Listed, ids: &[String]| one.ids.iter().any(|id| ids.contains(&id.to_lowercase()));
    let by_id = |one: &&Listed| among(one, &ids);
    let site = known.website.as_deref().filter(|_| checked).and_then(own_host);
    let by_site = |one: &&Listed| site.is_some() && domain(&one.website) == site && plain_name(&one.name) == name;
    // (Two of them may share an id: GnuPG's box links to OpenKeychain too.)
    let same_name = |one: &&Listed| plain_name(&one.name) == name;
    let found = list().iter().find(|one| (by_id(one) || among(one, &projects)) && same_name(one));
    let found = found.or_else(|| list().iter().find(by_id)).map(|one| (one, Matched::Itself));
    let (one, matched) = found.or_else(|| list().iter().find(by_site).map(|one| (one, Matched::NameAndWebsite)))?;
    let page = format!("https://www.privacyguides.org/en/{}/", one.page);
    let credit = Credit::new("Privacy Guides", page, CC_BY_SA_4, matched); // (not shown)
    Some(Recommended { credit })
}
