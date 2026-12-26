//! What a signed store answers itself, beside the lists it signs: a search of its own,
//! ratings and reviews, accounts, and apps it sells. All of it is optional, and each part
//! is an address in its signed file (`docs/STORES.md` has what is asked and answered).
//!
//! A server that answers questions can be broken into where a signed file cannot be
//! changed, so its answers are never what an install goes by:
//!
//! * a search answers with ids, and only the apps of those ids in the signed lists are
//!   shown;
//! * the address of a file that was bought is the server's to say, but what comes from it
//!   has to have the checksum in the signed list;
//! * reviews and ratings are words and numbers, shown as such.
//!
//! The person's sign-in goes to the addresses in the signed file and nowhere else, and
//! those have to be on one server: the one that gave the sign-in out is the only one
//! that is ever shown it.
//! Paying is between them and the store, on its own page in their browser: Crumpet
//! neither asks for nor sees anything of it.

use super::own::{valid_address, whole};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::Rating;
use crate::ratings::Review;
use crate::recipe::on_a_website;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

/// The `live` part of a store's file. An empty address is a part it does not have.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Live {
    pub search: String,
    pub ratings: String,
    pub reviews: String,
    /// Which apps the person who is signed in has bought.
    pub owned: String,
    /// Where a file they bought can be fetched from.
    pub files: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignIn>,
    /// Somebody shared this store as a plugin: none of its addresses is anything but a
    /// website's, and what anybody may ask of them is not asked anywhere else either,
    /// wherever they lead on to. (What is asked with the person's sign-in there follows its
    /// server as anywhere: that sign-in does not go along to another.)
    #[serde(skip)]
    pub shared: bool,
}

/// How to sign in: the "device flow" (RFC 8628). The store shows a code, the person
/// types it on the store's own page on any device, and no password comes near Crumpet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignIn {
    /// Where a code is asked for.
    pub device: String,
    /// Where the code becomes a sign-in, and an old sign-in a new one.
    pub token: String,
    pub client_id: String,
    pub scope: String,
}

/// A store the person added, and what it answers. Every address is whole and usable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedStore {
    /// Its short name, as in its apps' ids. Another store can have it later.
    pub slug: String,
    /// What is only ever this store (see `signed::id`): the sign-in is kept by it.
    pub id: String,
    pub name: String,
    pub live: Live,
}

const IDS_AT_MOST: usize = 100;
const REVIEWS_AT_MOST: usize = 50;

/// Only `https`, or this device itself, for whoever is building a store on it: a sign-in
/// must not cross a network in the open, and a store elsewhere has no business with the
/// programs that run here.
fn safe(base: &str, url: &str) -> bool {
    let here = |url: &str| ["http://127.0.0.1:", "http://localhost:"].iter().any(|here| url.starts_with(here));
    valid_address(url) && (url.starts_with("https://") || (here(url) && here(base)))
}

/// The server an address is on, with its port, to compare. (`valid_address` lets no
/// name and password through in front of it.)
pub fn server(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#', '\\']).next().unwrap_or("").to_lowercase()
}

impl Live {
    /// The first of the addresses the person's sign-in would go to that is not on the
    /// server that gives it out.
    fn strays(&self) -> Option<&str> {
        let sign_in = self.sign_in.as_ref()?;
        let home = server(&sign_in.token);
        let shown_to = [&sign_in.device, &self.owned, &self.files, &self.reviews];
        shown_to.into_iter().find(|url| !url.is_empty() && server(url) != home).map(String::as_str)
    }

    /// What is wrong with it, for whoever runs the store.
    pub fn problems(&self, base: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut with = self.clone();
        let written = with.fix(base);
        for (part, url) in written {
            found.push(format!(
                "live: {part} is not used: {url} is not an https:// address" // (not shown)
            ));
        }
        if let Some(stray) = with.strays() {
            found.push(format!(
                "live: nobody can sign in: {stray} is on another server than the sign-in's token address" // (not shown)
            ));
        }
        found
    }

    /// With each address made whole against the store's own, and those that cannot be
    /// used left out. A store whose sign-in would be shown to another server than the
    /// one that gave it has none.
    pub(super) fn beside(mut self, base: &str) -> Live {
        self.fix(base);
        if self.strays().is_some() {
            self.sign_in = None;
        }
        self
    }

    /// The same for a store somebody shared as a plugin: only what is on a website is left.
    /// (After [`Live::beside`], which makes the addresses whole.)
    pub(super) fn on_websites(mut self) -> Live {
        for url in [&mut self.search, &mut self.ratings, &mut self.reviews, &mut self.owned, &mut self.files] {
            if !on_a_website(url) {
                url.clear();
            }
        }
        self.sign_in = self.sign_in.filter(|to| on_a_website(&to.device) && on_a_website(&to.token));
        self.shared = true;
        self
    }

    /// May the store send the person, or a request of theirs, to this address?
    fn may_send_to(&self, url: &str) -> bool {
        !self.shared || on_a_website(url)
    }

    /// Ask one of its addresses something anybody may.
    fn get(&self, http: &dyn Http, url: &str) -> Result<String> {
        match self.shared {
            true => Ok(http.get_only(url, &on_a_website)?.0),
            false => http.get(url),
        }
    }

    /// Make the addresses whole. What was written for those that cannot be used.
    fn fix(&mut self, base: &str) -> Vec<(&'static str, String)> {
        let mut unusable = Vec::new();
        let mut fix = |part: &'static str, url: &mut String| {
            if url.is_empty() {
                return;
            }
            let whole = whole(base, url).filter(|url| safe(base, url)).unwrap_or_default();
            let written = std::mem::replace(url, whole);
            if url.is_empty() {
                unusable.push((part, written));
            }
        };
        fix("search", &mut self.search); // (not shown)
        fix("ratings", &mut self.ratings); // (not shown)
        fix("reviews", &mut self.reviews); // (not shown)
        fix("owned", &mut self.owned); // (not shown)
        fix("files", &mut self.files); // (not shown)
        self.sign_in = self.sign_in.take().and_then(|mut sign_in| {
            fix("device", &mut sign_in.device); // (not shown)
            fix("token", &mut sign_in.token); // (not shown)
            (!sign_in.device.is_empty() && !sign_in.token.is_empty() && !sign_in.client_id.is_empty())
                .then_some(sign_in)
        });
        unusable
    }

    /// Whether somebody who buys something there can have it from here.
    pub fn sells(&self) -> bool {
        self.sign_in.is_some() && !self.owned.is_empty() && !self.files.is_empty()
    }
}

/// An address with a question put to it.
fn ask(address: &str, question: &[(&str, &str)]) -> String {
    let mut url = address.to_string();
    for (name, value) in question {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str(&format!("{name}={}", url_encode(value)));
    }
    url
}

#[derive(Deserialize)]
struct Ids {
    #[serde(default, deserialize_with = "super::each")]
    apps: Vec<String>,
    /// The name of the account, where it is about one.
    #[serde(default)]
    account: String,
}

/// The ids the store's own search finds, the best first.
pub(super) fn search(http: &dyn Http, live: &Live, query: &str, limit: usize) -> Result<Vec<String>> {
    let limit = limit.min(IDS_AT_MOST).to_string();
    let found: Ids = serde_json::from_str(&live.get(http, &ask(&live.search, &[("q", query), ("limit", &limit)]))?)?;
    Ok(found.apps.into_iter().take(IDS_AT_MOST).collect())
}

#[derive(Deserialize)]
struct Stars {
    #[serde(default)]
    average: f32,
    #[serde(default)]
    count: u32,
    #[serde(default)]
    spread: [u32; 5],
}

/// What the store's people think of each of its apps, by the app's id.
pub(super) fn ratings(http: &dyn Http, live: &Live) -> Result<HashMap<String, Rating>> {
    let all: HashMap<String, serde_json::Value> = serde_json::from_str(&live.get(http, &live.ratings)?)?;
    let rating =
        |stars: Stars| Rating { stars: stars.average.clamp(0.0, 5.0), count: stars.count, spread: stars.spread };
    Ok(all
        .into_iter()
        .filter_map(|(id, stars)| Some((id, rating(serde_json::from_value(stars).ok()?))))
        .filter(|(_, rating)| rating.count > 0)
        .collect())
}

#[derive(Deserialize)]
struct Page {
    #[serde(default, deserialize_with = "super::each")]
    reviews: Vec<Written>,
    /// What to ask with for the next page. Empty: there is none.
    #[serde(default)]
    next: String,
}

#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct Written {
    stars: u8,
    title: String,
    text: String,
    author: String,
    date: String,
    version: String,
    language: String,
    link: String,
}

/// One page of what was written about an app, and the mark to ask for the next with.
pub(super) fn reviews(
    http: &dyn Http,
    live: &Live,
    app: &str,
    language: &str,
    mark: &str,
) -> Result<(Vec<Review>, String)> {
    let mut question = vec![("app", app), ("language", language)];
    if !mark.is_empty() {
        question.push(("after", mark));
    }
    let page: Page = serde_json::from_str(&live.get(http, &ask(&live.reviews, &question))?)?;
    let short = |text: &str, most: usize| text.trim().chars().take(most).collect::<String>();
    let reviews = page
        .reviews
        .into_iter()
        .filter(|review| (1..=5).contains(&review.stars))
        .take(REVIEWS_AT_MOST)
        .map(|review| Review {
            stars: review.stars,
            title: short(&review.title, 200),
            text: short(&review.text, 10_000),
            author: short(&review.author, 80),
            date: short(&review.date, 10),
            version: short(&review.version, 40),
            link: Some(review.link)
                .filter(|link| link.starts_with("https://") && valid_address(link) && live.may_send_to(link))
                .unwrap_or_default(),
            cut: false,
            language: short(&review.language, 10),
        })
        .collect();
    Ok((reviews, page.next.chars().take(300).collect()))
}

/// The person's sign-in as it is shown to the store.
fn bearer(access: &str) -> String {
    format!("Bearer {access}")
}

/// What the person has bought there: the apps' ids, and the name of their account.
pub fn owned(http: &dyn Http, live: &Live, access: &str) -> Result<(BTreeSet<String>, String)> {
    let answer: Ids = serde_json::from_str(&http.get_signed(&live.owned, &bearer(access))?)?;
    Ok((answer.apps.into_iter().collect(), answer.account.trim().chars().take(80).collect()))
}

/// The address a file can be fetched from by the person who bought it, good for a short
/// while. What comes from it still has to have the checksum in the signed list.
pub fn file_address(http: &dyn Http, live: &Live, access: &str, wanted: &Bought) -> Result<String> {
    #[derive(Deserialize)]
    struct At {
        url: String,
    }
    let question = [("app", wanted.app.as_str()), ("version", &wanted.version), ("file", &wanted.file)];
    let at: At = serde_json::from_str(&http.get_signed(&ask(&live.files, &question), &bearer(access))?)?;
    (safe(&live.files, &at.url) && live.may_send_to(&at.url))
        .then_some(at.url)
        .ok_or_else(|| Error::Parse("The store gave no address to download from.".into()))
}

/// Post a review under the person's account there, at their word. The store's own
/// reason where it does not take it.
pub fn write_review(
    http: &dyn Http,
    live: &Live,
    access: &str,
    app: &str,
    draft: &crate::reviewing::Draft,
    version: &str,
    language: &str,
) -> Result<()> {
    if let Some(problem) = draft.problem() {
        return Err(Error::Unsupported(problem.into()));
    }
    let body = serde_json::json!({
        "app": app, "stars": draft.stars, "title": draft.title.trim(), "text": draft.text.trim(),
        "version": version, "language": language,
    });
    let said = http.post_signed(&live.reviews, &bearer(access), &body.to_string())?;
    let refused =
        serde_json::from_str::<serde_json::Value>(&said).ok().and_then(|said| said["error"].as_str().map(String::from));
    match refused {
        Some(why) => Err(Error::Unsupported(why.trim().chars().take(300).collect())),
        None => Ok(()),
    }
}

/// How the address of a bought file is written until it is asked for, at its install.
const BOUGHT: &str = "crumpet-bought:"; // (not shown)
/// How the page an app is bought at is written.
const BUY: &str = "crumpet-buy:"; // (not shown)

/// One file of an app the person bought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bought {
    pub store: String,
    pub app: String,
    pub version: String,
    pub file: String,
}

impl Bought {
    pub fn written(&self) -> String {
        let parts = [&self.store, &self.app, &self.version, &self.file];
        format!("{BOUGHT}{}", parts.map(|part| url_encode(part)).join("/"))
    }

    pub fn read(address: &str) -> Option<Bought> {
        let mut parts = address.strip_prefix(BOUGHT)?.split('/').map(crate::demo::url_decode);
        let mut next = || parts.next().filter(|part| !part.is_empty());
        Some(Bought { store: next()?, app: next()?, version: next()?, file: next()? })
    }
}

pub(super) fn to_buy(page: &str) -> String {
    format!("{BUY}{page}")
}

/// The page to buy an app at, from the address its button has: the store's own word,
/// from its signed list, and only ever an `https` page for the browser.
pub fn buying_page(address: &str) -> Option<&str> {
    address.strip_prefix(BUY).filter(|page| page.starts_with("https://") && valid_address(page))
}
