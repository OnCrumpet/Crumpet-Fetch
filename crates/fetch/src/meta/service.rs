//! Which website an app's service is at, for what is known of websites and not of
//! apps: leaks, terms, two-step sign-in, deleting an account.
//!
//! A website is only taken for the app's where the app itself is that website, its
//! listing names it, or Wikidata's item does. What is then said names the website, so
//! that it is true whatever the app is: "Accounts at adobe.com leaked".

use super::{domain, plain_name, Known, Matched};

/// Hosts where many people have pages of their own: what is known of the host is not
/// known of a page there. (`sites.google.com/view/someone` is not Google.) Only an
/// address that is the host's front page is the host's own service.
const SHARED: [&str; 55] = [
    "apps.apple.com",
    "apps.microsoft.com",
    "archive.org",
    "bitbucket.org",
    "bsky.app",
    "buymeacoffee.com",
    "chrome.google.com",
    "chromewebstore.google.com",
    "code.google.com",
    "codeberg.org",
    "discord.com",
    "discord.gg",
    "docs.google.com",
    "drive.google.com",
    "f-droid.org",
    "facebook.com",
    "flathub.org",
    "framagit.org",
    "gitee.com",
    "github.com",
    "gitlab.com",
    "gog.com",
    "groups.google.com",
    "indiedb.com",
    "instagram.com",
    "ko-fi.com",
    "launchpad.net",
    "liberapay.com",
    "linkedin.com",
    "linktr.ee",
    "moddb.com",
    "notion.so",
    "opencollective.com",
    "patreon.com",
    "pinterest.com",
    "play.google.com",
    "reddit.com",
    "sites.google.com",
    "snapcraft.io",
    "sourceforge.net",
    "sr.ht",
    "steamcommunity.com",
    "steampowered.com",
    "store.epicgames.com",
    "t.me",
    "telegram.me",
    "threads.net",
    "tiktok.com",
    "twitch.tv",
    "twitter.com",
    "vk.com",
    "x.com",
    "xda-developers.com",
    "xdaforums.com",
    "youtube.com",
];

/// The same, where each has a name of their own under the host's: `someone.itch.io`.
const NAMED: [&str; 58] = [
    "app.render.com",
    "appspot.com",
    "azurewebsites.net",
    "bandcamp.com",
    "bearblog.dev",
    "blogspot.com",
    "bubble.io",
    "carrd.co",
    "codeberg.page",
    "ddns.net",
    "deviantart.com",
    "dreamwidth.org",
    "duckdns.org",
    "fandom.com",
    "fc2.com",
    "firebaseapp.com",
    "fly.dev",
    "gitbook.io",
    "github.io",
    "gitlab.io",
    "gumroad.com",
    "herokuapp.com",
    "itch.io",
    "jimdo.com",
    "jimdofree.com",
    "livejournal.com",
    "medium.com",
    "myfritz.net",
    "neocities.org",
    "netlify.app",
    "ngrok-free.app",
    "ngrok.app",
    "ngrok.io",
    "notion.site",
    "omg.lol",
    "onrender.com",
    "pages.dev",
    "pythonanywhere.com",
    "quickconnect.to",
    "railway.app",
    "readthedocs.io",
    "replit.app",
    "sourceforge.io",
    "squarespace.com",
    "substack.com",
    "synology.me",
    "ts.net",
    "tumblr.com",
    "typeform.com",
    "typepad.com",
    "vercel.app",
    "web.app",
    "webflow.io",
    "weebly.com",
    "wikidot.com",
    "wixsite.com",
    "wordpress.com",
    "workers.dev",
];

/// Is this address a page somebody has at a host where many people have them?
fn someones_page(url: &str, host: &str) -> bool {
    let front =
        url.split_once("://").and_then(|(_, rest)| rest.split_once('/')).is_none_or(|(_, path)| path.is_empty());
    SHARED.iter().chain(&NAMED).any(|shared| under(host, shared) && !(host == *shared && front))
}

/// The host of an address that is its app's or maker's own, not a page they have at a
/// host of many people's.
pub(super) fn own_host(url: &str) -> Option<String> {
    domain(url).filter(|host| !someones_page(url, host))
}

/// Is this page the front page of its site, or on a site with the app's or its maker's
/// name? An app may name any page as its website: a thread in a forum about it, an
/// article. What is known of that forum is not known of the app.
fn is_theirs(url: &str, host: &str, known: &Known) -> bool {
    let path = url.split_once("://").and_then(|(_, rest)| rest.split_once('/')).map_or("", |(_, path)| path);
    let site = plain_name(whole_site(host).split('.').next().unwrap_or(host));
    // (A Flathub id begins with its maker's website: `com.spotify.Client`.)
    let flathub = known.flathub.as_deref().and_then(|id| id.split('.').nth(1)).map(plain_name);
    let mut names = super::attacked::makers_named(known);
    names.push(plain_name(&known.name));
    names.extend(flathub);
    let alike =
        |name: &String| (site.len() > 3 && name.contains(&site)) || (name.len() > 3 && site.contains(name.as_str()));
    path.is_empty() || names.iter().any(|name| *name == site || alike(name))
}

/// Is `host` this site, or a part of it (`open.spotify.com` of `spotify.com`)?
pub(super) fn under(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// The website of the app's service, and how it is known to be: the site an app that
/// is a website opens, else the one its listing names, else Wikidata's. `None` where
/// that is only a page at a host everyone has pages at, or no public website at all.
pub fn site_of(known: &Known, wikidata: Option<&super::wikidata::Identity>) -> Option<(String, Matched)> {
    any_site_of(known, wikidata).filter(|(host, _)| is_public(host))
}

/// Endings people and their routers give a network at home or at work, beside those
/// [`crate::http::is_local`] knows. (None is handed out to anyone; `fritz.box` is a
/// router's own page.)
const AT_HOME: [&str; 10] =
    ["corp", "domain", "example", "fritz.box", "home", "intranet", "invalid", "localdomain", "private", "test"];

/// Is this a website everyone can open? The address of a person's own server is nobody
/// else's business, and nobody has written anything about it.
fn is_public(host: &str) -> bool {
    // (A name ending in digits alone is a bare address, however it is written.)
    let bare = host.rsplit('.').next().is_none_or(|end| end.chars().all(|c| c.is_ascii_digit()));
    let at_home = crate::http::is_local(host) || AT_HOME.iter().any(|end| under(host, end));
    !bare && !host.contains(['[', ':', '@']) && !at_home
}

fn any_site_of(known: &Known, wikidata: Option<&super::wikidata::Identity>) -> Option<(String, Matched)> {
    // An app that is a website: its id is the host it opens.
    if let Some(host) = known.app.strip_prefix("web:") {
        let host = host.split('/').next().unwrap_or(host).to_ascii_lowercase();
        if NAMED
            .iter()
            .any(|shared| host != *shared && host.strip_prefix("www.") != Some(shared) && under(&host, shared))
        {
            return None;
        }
        return Some((host.strip_prefix("www.").unwrap_or(&host).to_string(), Matched::Itself));
    }
    let listed = known.website.as_deref().and_then(|url| {
        let host = own_host(url).filter(|host| is_theirs(url, host, known))?;
        Some((host, Matched::Website))
    });
    listed.or_else(|| Some((own_host(&wikidata?.website)?, Matched::Wikidata)))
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

/// What stands before a country's two letters where its endings have two parts (`co.uk`,
/// `com.au`). Not told by their length: `app.n8n.io` is a part of `n8n.io`.
const IN_TWO: [&str; 20] = [
    "ac", "co", "com", "edu", "gen", "go", "gob", "gouv", "gov", "gv", "ltd", "me", "mil", "ne", "net", "nom", "or",
    "org", "plc", "sch",
];

/// The site a host belongs to, to ask a place about: `spotify.com` for
/// `open.spotify.com`, `bbc.co.uk` for `www.bbc.co.uk`.
pub(super) fn whole_site(host: &str) -> &str {
    let parts: Vec<&str> = host.split('.').collect();
    let two = parts.len() > 2 && parts[parts.len() - 1].len() == 2 && IN_TWO.contains(&parts[parts.len() - 2]);
    let from: usize =
        parts[..parts.len().saturating_sub(if two { 3 } else { 2 })].iter().map(|part| part.len() + 1).sum();
    &host[from..]
}
