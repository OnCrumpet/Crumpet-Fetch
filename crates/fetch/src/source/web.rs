//! Websites as apps.
//!
//! A website can be offered like any other app: "installing" one puts an entry among
//! the device's apps that opens the site. On a Linux TV it opens in Crumpet Browser
//! (<https://github.com/OnCrumpet/Crumpet-Browser>), a browser driven by a remote; anywhere
//! else, in the browser the person already uses.
//!
//! Three lists are bundled, and nothing is fetched to consult them:
//! * `data/web.json`: about ninety well-known sites, written by hand, with a name and
//!   what each is for. These are what the home page recommends.
//! * `data/web-top.txt`: the hosts among the thousand most visited by Chrome's users,
//!   so that a site is found by typing part of its name. Bare addresses, in no order,
//!   found by searching and never recommended. Gone through by hand: sites recognised as
//!   offering films, comics, broadcasts or programs with no sign of a right to are left out.
//! * `data/adult-hosts.txt.gz`: some sixty thousand addresses of sites for adults, so
//!   that one is recognised whether or not it is on the other two lists.
//!
//! Any other address can be typed and added.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::model::{valid_key, AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{FormFactor, Os, Platform};

/// Where Crumpet Browser is published; the store installs it like any other app.
pub const BROWSER: &str = "OnCrumpet/Crumpet-Browser";

/// A well-known site, from the list kept in `data/web.json`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Site {
    pub host: String,
    pub name: String,
    pub summary: String,
    /// What it is for: watch, listen, play, read, social, shop, tools, adult.
    #[serde(default)]
    pub kind: String,
    /// The category it is in (a key of `categories::ALL`), where that is not the usual one
    /// for what it is for.
    #[serde(default)]
    pub category: String,
    /// For people of 18 or over.
    #[serde(default)]
    pub adult: bool,
    /// Another address of the same service, whose picture is this service's own.
    /// For a site whose front page sends some visitors elsewhere: outside the United
    /// States hulu.com answers with Disney+, picture and all.
    #[serde(default)]
    pub icon_from: Option<String>,
    /// The address of the site's picture itself, where its pages name only one too
    /// small to show on a TV (Google's is 32 pixels across).
    #[serde(default)]
    pub icon: Option<String>,
    /// The page the app opens on, where the site's front page is not the one people
    /// came for: "/live" for a broadcaster whose front page is its news.
    #[serde(default)]
    pub start: Option<String>,
}

/// The bundled list. A broken file means no list, not a store that will not start;
/// an address that could not be opened is dropped.
pub fn sites() -> &'static [Site] {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        sites: Vec<Site>,
    }
    static LIST: std::sync::OnceLock<Vec<Site>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        let mut sites =
            serde_json::from_str::<File>(include_str!("../../data/web.json")).map(|f| f.sites).unwrap_or_default();
        sites.retain(|site| valid_key(SourceKind::Web, &site.host) && !site.name.trim().is_empty());
        sites
    })
}

/// The listed site at this address, with or without a leading "www.".
pub fn listed(host: &str) -> Option<&'static Site> {
    let bare = host.trim_start_matches("www.");
    sites().iter().find(|site| site.host == host || site.host == bare)
}

/// The address a site's app opens: its front page, or the page the list names for it.
pub fn address(host: &str) -> String {
    let start = listed(host).and_then(|site| site.start.as_deref()).filter(|path| path.starts_with('/'));
    format!("https://{host}{}", start.unwrap_or("/"))
}

/// The source. `tv`: the device is a TV, where sites open in Crumpet Browser.
pub struct Websites {
    pub tv: bool,
    os: Os,
}

impl Websites {
    pub fn new(platform: &Platform) -> Websites {
        Websites { tv: platform.os == Os::Linux && platform.form_factor == FormFactor::Tv, os: platform.os }
    }
}

/// The hosts among the thousand most visited, tidied. See the module's notes.
pub fn top_hosts() -> &'static [&'static str] {
    static LIST: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| hosts_in(include_str!("../../data/web-top.txt")))
}

/// The hosts of such a list that may be suggested.
fn hosts_in(list: &str) -> Vec<&str> {
    list.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && valid_key(SourceKind::Web, line))
        // (Also after the list is fetched again: such sites move to a new address
        // every few weeks, and no list of addresses keeps up.)
        .filter(|line| !named_in_an_order(line))
        .collect()
}

/// Widely visited addresses that are not what someone who types a service's name is
/// after: another address of the service, its help pages, its links for sharing; and a
/// stranger's site that has a service's name in its own.
const NOT_THE_SERVICE: &[&str] = &[
    // (not shown)
    "telegram.me",
    "telegram.org",
    "whatsapp.com",
    "faq.whatsapp.com",
    "outlook.office.com",
    "outlook.office365.com",
    "outlook.cloud.microsoft",
    "support.google.com",
    "policies.google.com",
    "myactivity.google.com",
    "drive.usercontent.google.com",
    "support.microsoft.com",
    "tiktokio.com",
    "snaptik.app",
];

/// Programs whose names are addresses, of pages that only tell of them: "paint.net" is
/// typed for the program, and the page draws nothing.
const ABOUT_A_PROGRAM: &[&str] = &["paint.net", "rocket.chat"]; // (not shown)

/// Every ending an internet address can have.
fn endings() -> &'static std::collections::HashSet<&'static str> {
    static LIST: std::sync::OnceLock<std::collections::HashSet<&'static str>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| include_str!("../../data/tlds.txt").lines().filter(|line| !line.starts_with('#')).collect())
}

/// The words of a text, lower-cased, without what stands between them.
fn said(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Is this a site for adults, by the bundled list of such addresses? A site counts
/// when it or any domain it sits under is listed, so `fr.example.com` follows
/// `example.com`. [The list is the "porn" extension of StevenBlack's hosts project
/// (MIT), which merges lists by Sinfonietta, BigDargon and Clefspeare13 (MIT) and by
/// Tiuxo and brijrajparmar27 (CC BY 4.0); fetched 2026-11-21.]
pub fn adult_host(host: &str) -> bool {
    static LIST: std::sync::OnceLock<Hosts> = std::sync::OnceLock::new();
    on_list(LIST.get_or_init(|| unpack(include_bytes!("../../data/adult-hosts.txt.gz"))), host)
}

/// The names of sites that a court had blocked for showing films without permission,
/// whatever address they are at today. [Delhi High Court, CS(COMM) 1279/2026, order of
/// 2026-12-11, as TorrentFreak reported it; only names seen on the list of visited sites.]
const NAMED_IN_AN_ORDER: &[&str] = &["movierulz", "filmyfly", "filmyzilla", "hdhub4u", "moviesda", "isaidub"]; // (not shown)

/// Does the address, but for its ending, bear one of those names? Such sites put a number
/// before or behind it. (Not letters: "moviesdatabase" is another's name.)
fn named_in_an_order(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host.split('.').rev().skip(1).any(|label| {
        NAMED_IN_AN_ORDER.contains(&label.trim_matches(|c: char| c.is_ascii_digit() || c == '-'))
            || NAMED_IN_AN_ORDER.contains(&label)
    })
}

/// Is this a gambling site, or one known for piracy? Such sites are shown like any
/// other when searched for, never recommended, and gone in Family mode. [Gambling:
/// the "gambling" extension of StevenBlack's hosts project, from lists by BigDargon
/// and Sinfonietta (MIT). Piracy: The Block List Project's piracy list (MIT by its own
/// header). Fetched 2026-11-21. The piracy list is short and misses a good deal.] The
/// gambling list is behind too: a site with "casino" in its name counts without being on
/// it. (A few are not one, a French supermarket among them, and are gone in Family mode.)
pub fn restricted_host(host: &str) -> bool {
    static GAMBLING: std::sync::OnceLock<Hosts> = std::sync::OnceLock::new();
    static PIRACY: std::sync::OnceLock<Hosts> = std::sync::OnceLock::new();
    host.to_ascii_lowercase().split('.').rev().skip(1).any(|label| label.contains("casino")) // (not shown)
        || named_in_an_order(host)
        || on_list(GAMBLING.get_or_init(|| unpack(include_bytes!("../../data/gambling-hosts.txt.gz"))), host)
        || on_list(PIRACY.get_or_init(|| unpack(include_bytes!("../../data/piracy-hosts.txt.gz"))), host)
}

/// A list of hosts, one a line, sorted: kept as the one text it is and looked up by
/// halving it. (As a set of seventy thousand strings of its own it took several times
/// the memory, for as long as the store ran.)
struct Hosts(String);

impl Hosts {
    fn contains(&self, host: &str) -> bool {
        let text = self.0.as_str();
        let (mut from, mut to) = (0, text.len());
        while from < to {
            // The line the middle falls in.
            let middle = from + (to - from) / 2;
            let begins =
                text.as_bytes()[from..middle].iter().rposition(|b| *b == b'\n').map_or(from, |at| from + at + 1);
            let ends = text.as_bytes()[begins..to].iter().position(|b| *b == b'\n').map_or(to, |at| begins + at);
            match text.as_bytes()[begins..ends].cmp(host.as_bytes()) {
                std::cmp::Ordering::Equal => return true,
                std::cmp::Ordering::Less => from = ends + 1,
                std::cmp::Ordering::Greater => to = begins,
            }
        }
        false
    }
}

fn unpack(packed: &[u8]) -> Hosts {
    use std::io::Read;
    let mut text = String::new();
    let _ = flate2::read::GzDecoder::new(packed).read_to_string(&mut text);
    if !text.lines().is_sorted() {
        let mut lines: Vec<&str> = text.lines().collect();
        lines.sort_unstable();
        text = lines.join("\n");
    }
    text.shrink_to_fit();
    Hosts(text)
}

/// A site counts when it or any domain it sits under is listed.
fn on_list(list: &Hosts, host: &str) -> bool {
    let host = host.trim_start_matches("www.").to_ascii_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    // The whole address, then each domain above it, stopping before the bare ending.
    (0..labels.len().saturating_sub(1)).any(|from| list.contains(&labels[from..].join(".")))
}

/// A website as the lists show it: the hand-written name and summary where there is one.
pub fn summary_of(host: &str) -> AppSummary {
    let known = listed(host);
    AppSummary {
        project: None,
        id: AppId::new(SourceKind::Web, host),
        name: known.map(|s| s.name.clone()).unwrap_or_else(|| host.trim_start_matches("www.").to_string()),
        author: host.to_string(),
        summary: known.map(|s| s.summary.clone()).unwrap_or_else(|| format!("The website {host}, opened like an app.")),
        popularity: None,
        homepage: format!("https://{host}/"),
        license: None,
        categories: known.map(|site| vec![crate::categories::key_of_site(site)]).unwrap_or_default(),
        game_kind: None,
        version: None,
        install_label: Some(Format::WebApp.label().to_string()),
        warning: None,
        // Where it is: its address stands for its source on a tile and a tab
        // ("netflix.com", not "Web apps").
        origin: Some(host.trim_start_matches("www.").to_string()),
        installed_version: None,
        installed_size: None,
        links: Vec::new(),
        agreements: Vec::new(),
        rating: None,
        icon_url: None,
        downloads: None,
        verified: false,
        momentum: None,
        price: None,
        discount: None,
        controls: Default::default(),
        adult: known.is_some_and(|s| s.adult) || adult_host(host),
        min_age: None,
        restricted: restricted_host(host),
        space: None,
        also_needs: None,
        cloud_saves: false,
        through_proton: false,
        beside: None,
        released: None,
        to_come: false,
        adds_to: None,
        owned: false,
    }
}

/// Every listed website, for the one row that is only websites: the most used first, by
/// what the stores count (`charts`), then the rest by name. Nothing for adults.
pub fn featured(charts: &crate::charts::Charts) -> Vec<AppSummary> {
    let mut fit: Vec<(f32, &Site)> =
        sites().iter().filter(|site| !site.adult).map(|site| (charts.of_site(&site.host).score, site)).collect();
    fit.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
    fit.into_iter().map(|(_, site)| summary_of(&site.host)).collect()
}

impl Source for Websites {
    fn kind(&self) -> SourceKind {
        SourceKind::Web
    }

    /// Wherever there is a browser to open them in: Crumpet Browser on a Linux TV, the
    /// person's own browser on a computer or a phone.
    fn available_on(&self, platform: &Platform) -> bool {
        matches!(platform.os, Os::Linux | Os::Windows | Os::MacOs | Os::Android)
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let words = said(query);
        // A site is found by its name, its address or what it is for ("watch", "music"):
        // by words of theirs that begin with what was typed. (By any part of them, "x"
        // was Netflix, and "lm studio" Vimeo's "film-makers and studios".)
        let has = |theirs: &[String], word: &String| match word.chars().count() {
            0..=2 => theirs.contains(word),
            _ => theirs.iter().any(|one| one.starts_with(word.as_str())),
        };
        let mut hits: Vec<AppSummary> = sites()
            .iter()
            .filter(|s| {
                let theirs = said(&format!("{} {} {} {}", s.name, s.host, s.summary, s.kind));
                !words.is_empty() && words.iter().all(|word| has(&theirs, word))
            })
            .map(|s| summary_of(&s.host))
            .collect();
        // Then the widely visited ones, by the name in their address: whole, or its
        // first five letters or more. ("jan" was a chat site, "affinity" the end of
        // another's name.)
        let typed_word = query.trim().to_lowercase();
        if typed_word.chars().count() >= 3 && !typed_word.contains(char::is_whitespace) {
            let mut more: Vec<&str> = top_hosts()
                .iter()
                .copied()
                .filter(|host| {
                    let long = typed_word.chars().count() >= 5;
                    let named = |label: &str| label == typed_word || (long && label.starts_with(typed_word.as_str()));
                    // (Not its ending: "recip" found a site whose address ends in ".recipes".)
                    let called = host.rsplit_once('.').map_or(*host, |(called, _)| called);
                    *host == typed_word || called.split('.').any(named)
                })
                .filter(|host| {
                    !NOT_THE_SERVICE.contains(host)
                        && !ABOUT_A_PROGRAM.contains(host)
                        && !hits.iter().any(|h| h.id.key == *host)
                })
                // A listed site's other addresses (fr.wikipedia.org) are that site.
                .filter(|host| !sites().iter().any(|site| host.ends_with(&format!(".{}", site.host))))
                .collect();
            // The address that starts with what was typed first, shorter before longer.
            more.sort_by_key(|host| (!host.starts_with(typed_word.as_str()), host.len()));
            hits.extend(more.into_iter().take(8).map(summary_of));
        }
        // Someone typed an address: offer exactly that site.
        let typed = query.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/');
        let typed = typed.to_lowercase();
        // (Of an ending that exists: "node.js" and "f.lux" are programs, not addresses.)
        let real = typed.rsplit('.').next().is_some_and(|ending| endings().contains(ending));
        if real
            && valid_key(SourceKind::Web, &typed)
            && !ABOUT_A_PROGRAM.contains(&typed.as_str())
            && !hits.iter().any(|h| h.id.key == typed)
        {
            hits.insert(0, summary_of(&typed));
        }
        hits.truncate(limit.max(1));
        Ok(hits)
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        if !valid_key(SourceKind::Web, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not a website's address")));
        }
        // (How it suits a TV is Crumpet Browser's word: see `browser_profiles`.)
        Ok(summary_of(key))
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let site = self.summary(key)?;
        Ok(vec![Release {
            // A website has no versions: it is whatever the site serves today.
            version: "web".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            // Crumpet Browser is only spoken of where it is what opens the site.
            notes: if self.tv {
                format!(
                    "This is a website, not a program. Adding it puts {} among this TV's apps; it opens in Crumpet Browser, a browser for TVs. Nothing is downloaded, and the site can be removed again from your library.",
                    site.name
                )
            } else {
                format!(
                    "This is a website, not a program. Adding it puts {} among this device's apps; it opens in your browser. Nothing is downloaded, and the site can be removed again from your library.",
                    site.name
                )
            },
            assets: vec![Asset {
                name: site.name,
                size: 0,
                url: address(key),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::WebApp,
                    // Any system: it is an address. Named as this one so that it is
                    // offered here.
                    os: TargetOs::Known(self.os),
                    arch: TargetArch::Any,
                    libc: None,
                    // On a TV it opens in Crumpet Browser; elsewhere in the usual browser.
                    tv: self.tv,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            }],
        }])
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::WebApp.label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_can_open_on_the_page_people_came_for() {
        // TSN's front page is news; what there is to watch is on its own page.
        assert_eq!(address("tsn.ca"), "https://tsn.ca/live");
        // Xbox's front page sells consoles and games; its games in the cloud are on theirs.
        assert_eq!(address("xbox.com"), "https://xbox.com/play");
        assert_eq!(address("netflix.com"), "https://netflix.com/");
        assert_eq!(address("unlisted.example"), "https://unlisted.example/");
        let files = Websites { tv: true, os: Os::Linux }.releases("tsn.ca").unwrap().remove(0).assets;
        assert_eq!(files[0].url, "https://tsn.ca/live");
        // It is still the one site, found and pictured by its own address.
        assert_eq!(summary_of("tsn.ca").homepage, "https://tsn.ca/");
        for site in sites() {
            assert!(site.start.as_deref().is_none_or(|path| path.starts_with('/')), "{}", site.host);
        }
    }

    const ON_TV: Websites = Websites { tv: true, os: Os::Linux };

    fn tv() -> Platform {
        let mut p = Platform::preset("linux-x64-debian").unwrap();
        p.form_factor = FormFactor::Tv;
        p
    }

    #[test]
    fn websites_are_offered_wherever_there_is_a_browser() {
        assert!(ON_TV.available_on(&tv()));
        for preset in ["linux-x64-debian", "windows-x64", "macos-arm64", "android-arm64"] {
            let platform = Platform::preset(preset).unwrap();
            let sites = Websites::new(&platform);
            assert!(sites.available_on(&platform), "{preset}");
            assert!(!sites.tv, "{preset}: its own browser, not Crumpet Browser");
        }
        assert!(Websites::new(&tv()).tv);
    }

    #[test]
    fn a_site_is_found_by_name_or_by_typing_its_address() {
        let ids =
            |q: &str| -> Vec<String> { ON_TV.search(q, 8).unwrap().into_iter().map(|a| a.id.to_string()).collect() };
        assert_eq!(ids("chess"), ["web:lichess.org", "web:chess.com"]);
        assert_eq!(ids("free books"), ["web:archive.org", "web:gutenberg.org"]);
        assert_eq!(ids("https://Example.org/"), ["web:example.org"], "any address can be added");
        assert_eq!(ids("wikipedia.org"), ["web:wikipedia.org"], "a listed site is not offered twice");
        assert!(ids("zzzz").is_empty());
        assert!(ids("not a site").is_empty());
    }

    /// Seen among 501 well-known apps: a chat site for "jan", Netflix for "x", and an
    /// app that opens nothing for "node.js".
    #[test]
    fn a_part_of_a_word_or_a_name_with_a_dot_is_not_a_site() {
        let ids = |q: &str| -> Vec<String> { ON_TV.search(q, 8).unwrap().into_iter().map(|a| a.id.key).collect() };
        assert_eq!(ids("x"), ["x.com"]);
        assert!(ids("jan").is_empty() && ids("affinity").is_empty());
        assert_eq!(ids("box"), ["box.com"]);
        assert!(ids("lm studio").is_empty() && ids("node.js").is_empty() && ids("f.lux").is_empty());
        assert!(ids("paint.net").is_empty() && ids("rocket.chat").is_empty(), "pages about a program");
        assert_eq!(ids("Disney+"), ["disneyplus.com"]);
        assert!(!ids("tiktok").contains(&"tiktokio.com".to_string()));
        assert_eq!(ids("telegram"), ["web.telegram.org"]);
        assert_eq!(ids("google sheets"), ["sheets.google.com"]);
    }

    #[test]
    fn a_site_is_one_thing_to_add_on_a_tv_or_a_computer() {
        let release = &ON_TV.releases("lichess.org").unwrap()[0];
        let asset = &release.assets[0];
        assert_eq!((asset.name.as_str(), asset.url.as_str()), ("Lichess", "https://lichess.org/"));
        let info = asset.info.clone().unwrap();
        assert!(crate::compat::evaluate(&info, &tv()).usable());
        assert!(info.tv, "on a TV it opens in Crumpet Browser");
        // Crumpet Browser is spoken of there, where it is what opens the site and what makes
        // the site work from the sofa. A computer hears of neither.
        assert!(release.notes.contains("Crumpet Browser, a browser for TVs"));
        // Driven by Crumpet Browser with a remote; not made for a TV, as no profile
        // of the browser's gives it a TV interface.
        let on_tv = ON_TV.summary("lichess.org").unwrap();
        assert_eq!(on_tv.fit_for_tv(), crate::model::Fit::TvWorkable);
        // On a computer it is offered too, to open in the browser already there.
        let debian = Platform::preset("linux-x64-debian").unwrap();
        let said = Websites::new(&debian).releases("lichess.org").unwrap().remove(0).notes;
        assert!(said.contains("opens in your browser") && !said.contains("Crumpet Browser"), "{said}");
        assert_eq!(Websites::new(&debian).summary("lichess.org").unwrap().controls, Default::default());
        let there = Websites::new(&debian).releases("lichess.org").unwrap()[0].assets[0].info.clone().unwrap();
        assert!(!there.tv && crate::compat::evaluate(&there, &debian).usable());
        let windows = Platform::preset("windows-x64").unwrap();
        let on_windows = Websites::new(&windows).releases("lichess.org").unwrap()[0].assets[0].info.clone().unwrap();
        assert!(crate::compat::evaluate(&on_windows, &windows).usable());
        assert!(ON_TV.releases("../etc").is_err());
        assert!(ON_TV.summary("no-dot").is_err());
    }
}

#[cfg(test)]
mod list_tests {
    use super::*;
    use crate::charts::Charts;

    const ON_TV: Websites = Websites { tv: true, os: Os::Linux };

    #[test]
    fn sites_for_adults_are_recognised_from_the_bundled_list() {
        assert!(adult_host("pornhub.com") && adult_host("www.pornhub.com") && adult_host("fr.pornhub.com"));
        for ordinary in ["wikipedia.org", "example.org", "youtube.com", "com", "", "bbc.co.uk"] {
            assert!(!adult_host(ordinary), "{ordinary}");
        }
        // A typed address nobody listed by hand is still marked.
        let typed = ON_TV.summary("fr.pornhub.com").unwrap();
        assert!(typed.adult);
    }

    #[test]
    fn gambling_and_piracy_sites_are_marked_and_none_is_recommended() {
        assert!(
            restricted_host("bet365.com") || restricted_host("pokerstars.com"),
            "a well-known betting site is listed"
        );
        assert!(restricted_host("1337x.to") || restricted_host("thepiratebay.org"), "and a well-known piracy site");
        assert!(restricted_host("casinoplus.com.ph"), "not on the list, and says so itself");
        assert!(!restricted_host("wikipedia.org") && !restricted_host("netflix.com"));
        // Nothing written into the list by hand is one, and so nothing on the home page.
        assert!(
            sites().iter().all(|site| !restricted_host(&site.host)),
            "{:?}",
            sites().iter().find(|s| restricted_host(&s.host)).map(|s| &s.host)
        );
        assert!(featured(&Charts::bundled()).iter().all(|app| !app.restricted && !app.adult));
        // The ones most used are there to be promoted.
        let home: Vec<String> = featured(&Charts::bundled()).into_iter().map(|app| app.name).collect();
        for name in ["YouTube", "Netflix", "Twitch", "Spotify", "Disney+"] {
            assert!(home.contains(&name.to_string()), "{name}: {home:?}");
        }
    }

    /// Found by Crumpet OS's audience: "recip", typed for recipes, gave a site a court had
    /// blocked, by the ending of its address.
    #[test]
    fn a_site_is_not_found_by_the_ending_of_its_address() {
        let ids = |q: &str| -> Vec<String> { ON_TV.search(q, 20).unwrap().into_iter().map(|a| a.id.key).collect() };
        for (typed, ending) in [("cloud", ".cloud"), ("health", ".health"), ("microsoft", ".microsoft")] {
            // Only by a word before the ending, or by a listed site's name or what it is for.
            for host in ids(typed).iter().filter(|host| listed(host).is_none() && host.ends_with(ending)) {
                let called = host.rsplit_once('.').unwrap().0;
                assert!(called.split('.').any(|label| label.starts_with(typed)), "{typed}: {host}");
            }
        }
        assert!(top_hosts().contains(&"xnxx.health") && !ids("health").contains(&"xnxx.health".to_string()));
        assert!(ids("zalan").contains(&"zalando.de".to_string()), "still by its name");
    }

    #[test]
    fn a_site_a_court_had_blocked_is_never_suggested_whatever_its_address() {
        for name in NAMED_IN_AN_ORDER {
            assert!(!top_hosts().iter().any(|host| host.contains(name)), "{name}");
            assert!(ON_TV.search(name, 20).unwrap().is_empty(), "{name}");
            // Whoever types the whole address has it, marked, so that Family mode leaves it out.
            for host in [format!("new7.{name}.example"), format!("5{name}.example"), format!("{name}36.example")] {
                assert!(ON_TV.summary(&host).unwrap().restricted, "{host}");
            }
        }
        assert!(!restricted_host("example.moviesda"), "an ending is no name");
        assert!(!restricted_host("moviesdatabase.example"), "nor is the beginning of another's");
        // A list fetched anew may hold one again.
        assert_eq!(hosts_in("# made up\nkept.example\n7movierulz.example\nnew.moviesda-2.example\n"), ["kept.example"]);
    }

    /// Family mode knows a site by its marks alone, so one that plainly needs a mark and has
    /// none is not on the list. (To be gone through again after the list is fetched anew.)
    #[test]
    fn no_much_visited_site_that_is_plainly_for_adults_or_betting_goes_unmarked() {
        let plain = ["porn", "xnxx", "xvideo", "xhamster", "xxx", "missav", "faphouse", "satta", "dpboss"]; // (not shown)
        for host in top_hosts().iter().filter(|host| plain.iter().any(|word| host.contains(word))) {
            assert!(adult_host(host) || restricted_host(host), "{host}");
        }
    }

    #[test]
    fn widely_visited_sites_are_found_by_part_of_their_address_but_not_recommended() {
        let top = top_hosts();
        assert!(top.len() > 750 && top.contains(&"archive.org"), "{}", top.len());
        assert!(!top.iter().any(|h| h.starts_with("www.") || h.starts_with("accounts.")));
        // A site only on that list is found by searching.
        let only_there = top.iter().find(|h| listed(h).is_none() && !adult_host(h) && h.len() > 8).unwrap();
        let word = only_there.split('.').next().unwrap();
        let found: Vec<String> = ON_TV.search(word, 20).unwrap().into_iter().map(|a| a.id.key).collect();
        assert!(found.iter().any(|h| h == only_there), "{word}: {found:?}");
        // The home page's row of websites comes only from the hand-written list: all
        // of it that is fit to recommend, the most used first and not the list's own order.
        let row = featured(&Charts::bundled());
        assert_eq!(row.len(), sites().iter().filter(|s| !s.adult).count());
        assert!(row.iter().all(|site| !site.adult && listed(&site.id.key).is_some()));
        let at = |name: &str| row.iter().position(|site| site.name == name).unwrap();
        for used in ["YouTube", "Netflix", "Spotify"] {
            assert!(at(used) < at("Lichess") && at("Lichess") < at("Vimeo"), "{used}: {}", at(used));
        }
    }

    #[test]
    fn the_bundled_list_is_sound_and_keeps_adult_sites_off_the_home_page() {
        let all = sites();
        assert!(all.len() >= 80, "{}", all.len());
        let mut hosts: Vec<&str> = all.iter().map(|s| s.host.as_str()).collect();
        hosts.sort_unstable();
        hosts.dedup();
        assert_eq!(hosts.len(), all.len(), "each site once");
        assert!(all.iter().all(|s| !s.summary.is_empty() && !s.kind.is_empty()));
        // Sites for adults are on the list so that they can be recognised, marked as such.
        let adult: Vec<&Site> = all.iter().filter(|s| s.adult).collect();
        assert!(!adult.is_empty() && adult.iter().all(|s| s.kind == "adult"));
        assert!(ON_TV.summary(&adult[0].host).unwrap().adult);
        assert!(ON_TV.summary(&format!("www.{}", adult[0].host)).unwrap().adult, "with or without www");
        assert!(!ON_TV.summary("wikipedia.org").unwrap().adult);
        // None of them is in the home page's row.
        let home = featured(&Charts::bundled());
        assert!(home.len() >= 8 && home.iter().all(|app| !app.adult));
        assert!(home.iter().any(|app| app.name == "YouTube"));
        // Found by what they are for, too.
        let music: Vec<String> = ON_TV.search("listen", 50).unwrap().into_iter().map(|a| a.name).collect();
        assert!(music.contains(&"Spotify".to_string()), "{music:?}");
    }

    #[test]
    fn a_host_is_found_in_a_list_wherever_it_stands_and_only_whole() {
        use std::io::Write;
        let list = |text: &str| {
            let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            packed.write_all(text.as_bytes()).unwrap();
            unpack(&packed.finish().unwrap())
        };
        let all = ["a.example", "b.example", "bb.example", "c-d.example", "c.example", "z.example"];
        for count in 0..=all.len() {
            let given = &all[..count];
            // With and without a line's end after the last, in order and not.
            let turned: Vec<&str> = given.iter().rev().copied().collect();
            for text in [given.join("\n"), given.join("\n") + "\n", turned.join("\n") + "\n"] {
                let hosts = list(&text);
                for host in all {
                    assert_eq!(hosts.contains(host), given.contains(&host), "{host} in {text:?}");
                }
                for not in ["a", "a.exampl", "a.example\nb.example", "example", "zz.example", "0.example"] {
                    assert!(!hosts.contains(not), "{not:?} in {text:?}");
                }
            }
        }
        // The bundled ones, every one of them found.
        for packed in [
            include_bytes!("../../data/piracy-hosts.txt.gz").as_slice(),
            include_bytes!("../../data/gambling-hosts.txt.gz"),
        ] {
            let hosts = unpack(packed);
            assert!(hosts.0.lines().count() > 1000);
            assert!(hosts.0.lines().all(|host| hosts.contains(host)));
        }
    }
}
