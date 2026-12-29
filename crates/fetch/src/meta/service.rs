//! Which website an app's service is at, for what is known of websites and not of
//! apps: leaks, terms, two-step sign-in, deleting an account.
//!
//! A website is only taken for the app's where the app itself is that website, its
//! listing names it, or Wikidata's item does. What is then said names the website, so
//! that it is true whatever the app is: "Accounts at adobe.com leaked".

use super::{domain, Known, Matched};

/// Hosts where many people have pages of their own: what is known of the host is not
/// known of a page there. (`sites.google.com/view/someone` is not Google.) Only an
/// address that is the host's front page is the host's own service.
const SHARED: [&str; 56] = [
    "apps.apple.com",
    "apps.microsoft.com",
    "archive.org",
    "bandcamp.com",
    "bitbucket.org",
    "blogspot.com",
    "codeberg.org",
    "codeberg.page",
    "discord.com",
    "discord.gg",
    "docs.google.com",
    "drive.google.com",
    "f-droid.org",
    "facebook.com",
    "flathub.org",
    "gitbook.io",
    "github.com",
    "github.io",
    "gitlab.com",
    "gitlab.io",
    "gog.com",
    "gumroad.com",
    "herokuapp.com",
    "indiedb.com",
    "instagram.com",
    "itch.io",
    "ko-fi.com",
    "launchpad.net",
    "linktr.ee",
    "medium.com",
    "moddb.com",
    "neocities.org",
    "netlify.app",
    "notion.site",
    "pages.dev",
    "patreon.com",
    "play.google.com",
    "readthedocs.io",
    "reddit.com",
    "sites.google.com",
    "snapcraft.io",
    "sourceforge.io",
    "sourceforge.net",
    "steamcommunity.com",
    "steampowered.com",
    "store.epicgames.com",
    "t.me",
    "tumblr.com",
    "twitch.tv",
    "twitter.com",
    "vercel.app",
    "web.app",
    "wixsite.com",
    "wordpress.com",
    "x.com",
    "youtube.com",
];

/// Is this address a page somebody has at a host where many people have them?
fn someones_page(url: &str, host: &str) -> bool {
    let front =
        url.split_once("://").and_then(|(_, rest)| rest.split_once('/')).is_none_or(|(_, path)| path.is_empty());
    SHARED.iter().any(|shared| under(host, shared) && !(host == *shared && front))
}

/// Is `host` this site, or a part of it (`open.spotify.com` of `spotify.com`)?
pub(super) fn under(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// The website of the app's service, and how it is known to be: the site an app that
/// is a website opens, else the one its listing names, else Wikidata's. `None` where
/// that is only a page at a host everyone has pages at.
pub fn site_of(known: &Known, wikidata: Option<&super::wikidata::Identity>) -> Option<(String, Matched)> {
    // An app that is a website: its id is the host it opens.
    if let Some(host) = known.app.strip_prefix("web:") {
        let host = host.split('/').next().unwrap_or(host).to_ascii_lowercase();
        return Some((host.strip_prefix("www.").unwrap_or(&host).to_string(), Matched::Itself));
    }
    let listed = known.website.as_deref().map(|url| (url, Matched::Website));
    let theirs = wikidata.map(|identity| (identity.website.as_str(), Matched::Wikidata));
    listed
        .into_iter()
        .chain(theirs)
        .find_map(|(url, how)| Some((domain(url).filter(|host| !someones_page(url, host))?, how)))
}

/// The host and each site it is a part of, the nearest first: `music.apple.com`, then
/// `apple.com`. Not the ending itself (`com`).
pub(super) fn climb(host: &str) -> Vec<&str> {
    let mut all = vec![host];
    let mut rest = host;
    while let Some((_, up)) = rest.split_once('.').filter(|(_, up)| up.contains('.')) {
        all.push(up);
        rest = up;
    }
    all
}

/// The site a host belongs to, to ask a place about: `spotify.com` for
/// `open.spotify.com`, `bbc.co.uk` for `www.bbc.co.uk`. (Endings in two parts are told
/// by their length: two letters, after three or fewer.)
pub(super) fn whole_site(host: &str) -> &str {
    let parts: Vec<&str> = host.split('.').collect();
    let two = parts.len() > 2 && parts[parts.len() - 1].len() == 2 && parts[parts.len() - 2].len() <= 3;
    let from: usize =
        parts[..parts.len().saturating_sub(if two { 3 } else { 2 })].iter().map(|part| part.len() + 1).sum();
    &host[from..]
}
