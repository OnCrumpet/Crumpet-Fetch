//! Google Play, as far as Google lets a program look.
//!
//! * `GET https://play.google.com/store/apps/details?id=<package>&hl=en&gl=<country>`
//!
//! Google publishes no catalog for other programs to ask. Its `robots.txt` (read on
//! 2026-11-23) lets programs read an app's own page and forbids its search, its lists
//! of reviews and everything behind them, so this source does exactly that much: it
//! reads the page of an app whose name it already has, and never searches Google
//! Play. An app gets here by its link being pasted, or by being one of the names
//! everyone knows (`essentials`), which carry their Google Play names. A search finds
//! those by name, from the list Crumpet Market carries, without asking Google anything.
//!
//! A page describes its app in a block of structured data (schema.org's
//! `SoftwareApplication`): name, maker, picture, rating, how many rated it, price and
//! currency. The rest of the page is Google's to change, so what is read from it (how many
//! installed it, ads and purchases inside, kinds, pictures, the long description) is left
//! out where it is not found, and nothing depends on it.
//! Only Google Play can install from Google Play, so the store hands over to it.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Rating, Release, SourceKind};
use crate::platform::{Os, Platform};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub const PLAY: &str = "https://play.google.com";

/// Where Google Play serves its pictures, and what asks for one at 512 across (see
/// `own_picture`).
const PICTURES: &str = "https://play-lh.googleusercontent.com/";
const SIZE: &str = "=s512";

/// Its category that holds the others of games.
const ALL_GAMES: &str = "GAME";

pub struct GooglePlay {
    http: Arc<dyn Http>,
    site: String,
    /// Whose prices to ask for.
    country: String,
}

/// An app's page on Google Play, which Android opens in Google Play itself.
pub fn store_page(package: &str) -> String {
    format!("{PLAY}/store/apps/details?id={package}")
}

/// Where the pictures of the apps on this library's lists are, by package, each with the
/// day it was first found there (see `scripts/play-icons.py`).
fn known_pictures() -> &'static HashMap<&'static str, (&'static str, &'static str)> {
    static KNOWN: OnceLock<HashMap<&str, (&str, &str)>> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let lines = include_str!("../../data/play-icons.txt").lines().filter(|line| !line.starts_with('#'));
        lines
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(app, rest)| Some((app, rest.split_once(' ')?)))
            .collect()
    })
}

/// The address to ask for an app's picture: the picture's own where it is known, else that
/// of the app's page, which names it. For `icons::fetch_picture`, which knows both.
pub(crate) fn picture_of(package: &str) -> String {
    match known_pictures().get(package) {
        Some((picture, _)) => format!("{PICTURES}{picture}{SIZE}"),
        None => store_page(package),
    }
}

/// The app an address made by `picture_of` is for.
pub(crate) fn pictured(url: &str) -> Option<String> {
    if is_page(url) {
        let package = url.strip_prefix(&store_page(""))?;
        return crate::model::valid_key(SourceKind::GooglePlay, package).then(|| package.to_string());
    }
    let picture = url.strip_prefix(PICTURES)?.strip_suffix(SIZE)?;
    known_pictures().iter().find(|(_, (known, _))| *known == picture).map(|(package, _)| package.to_string())
}

/// Is this an address Google Play's pictures are asked for by: a picture's, or the page
/// that names one?
pub(crate) fn gives(url: &str) -> bool {
    url.starts_with(PICTURES) || pictured(url).is_some()
}

/// Was the picture this library's list has for an app first found there after this moment
/// (in seconds since 1970)?
pub(crate) fn listed_after(package: &str, then: u64) -> bool {
    let day = known_pictures().get(package).and_then(|(_, day)| crate::model::days_from_date(day));
    day.is_some_and(|day| day > (then / 86_400) as i64)
}

/// Is this the address of an app's page, not of a picture?
pub(crate) fn is_page(url: &str) -> bool {
    url.starts_with(&store_page(""))
}

/// Where the app's own page says its picture is. `Err` too where what came is not a page
/// of an app: that says nothing about its picture.
pub(crate) fn picture_on_page(http: &dyn Http, package: &str) -> Result<Option<String>> {
    let page = http.get(&format!("{}&hl=en", store_page(package)))?;
    let app =
        described(&page).ok_or_else(|| Error::Parse(format!("Google Play's page for {package} could not be read.")))?;
    Ok(app.image.as_deref().and_then(own_picture))
}

/// The block of structured data in a page, if it has one.
fn described(page: &str) -> Option<Described> {
    let mut rest = page;
    while let Some(at) = rest.find("<script type=\"application/ld+json\"") {
        let block = &rest[at..];
        let start = block.find('>')? + 1;
        let end = block.find("</script>")?;
        if let Ok(found) = serde_json::from_str::<Described>(block.get(start..end)?) {
            if found.kind == "SoftwareApplication" {
                return Some(found);
            }
        }
        rest = &block[end..];
    }
    None
}

/// "500M+" beside the word Downloads, as a number: at least this many.
fn installs(page: &str) -> Option<u64> {
    let before = &page[..page.find(">Downloads<")?];
    // The figure is the last piece of text before the label, a few tags back. (Counted
    // in tags, not bytes: a cut may fall inside a letter of a maker's name.)
    let text = before
        .rsplit('>')
        .take(12)
        .map(|piece| piece.split('<').next().unwrap_or("").trim())
        .find(|t| t.ends_with('+'))?;
    let figure = text.trim_end_matches('+').replace(',', "");
    let (digits, times) = match figure.chars().last()? {
        'K' => (&figure[..figure.len() - 1], 1e3),
        'M' => (&figure[..figure.len() - 1], 1e6),
        'B' => (&figure[..figure.len() - 1], 1e9),
        _ => (figure.as_str(), 1.0),
    };
    digits.parse::<f64>().ok().filter(|n| *n > 0.0).map(|n| (n * times) as u64)
}

/// Does the page say this under the app's name, where Google Play says how it earns its
/// money? (Not anywhere on the page: a description may say it of something else.)
fn earns_by(page: &str, how: &str) -> bool {
    let top = page.split("data-g-id=\"description\"").next().unwrap_or_default();
    top.contains(&format!(">{how}</span>"))
}

/// The kinds Google Play files an app under: "Role Playing", "Turn-based RPG".
fn kinds(page: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for part in page.split("itemprop=\"genre\"").skip(1) {
        // (Its name is the next piece of text.)
        let name = part.split('>').skip(1).filter_map(|piece| piece.split('<').next()).find(|t| !t.trim().is_empty());
        let name = name.map(|name| super::flathub::strip_html(name).trim().to_string()).unwrap_or_default();
        if !name.is_empty() && name.chars().count() <= 30 && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// The pictures of the app itself, each once: the page has them again for a tablet and a
/// computer.
fn screenshots(page: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for tag in page.split("<img ").skip(1).filter_map(|rest| rest.split('>').next()) {
        if !tag.contains("alt=\"Screenshot ") {
            continue;
        }
        let address = tag.split("src=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or_default();
        let bare = address.split('=').next().unwrap_or_default();
        if own_picture(bare).is_some() && !found.iter().any(|seen| seen.starts_with(bare)) {
            // (At most this large, in its own shape.)
            found.push(format!("{bare}=w1052-h592"));
        }
    }
    found
}

/// What its makers write of it at length, a line for a line.
fn at_length(page: &str) -> Option<String> {
    let text = page.split("data-g-id=\"description\"").nth(1)?;
    let text = text.split_once('>')?.1.split("</div>").next()?;
    let lines: Vec<String> =
        text.split("<br>").map(|line| super::flathub::strip_html(line).trim().to_string()).collect();
    let text = lines.join("\n").trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[derive(Deserialize)]
struct Described {
    #[serde(rename = "@type", default)]
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    author: Option<Named>,
    #[serde(rename = "aggregateRating", default)]
    rating: Option<Rated>,
    /// Its category, as the ids in Google Play's addresses: "VIDEO_PLAYERS".
    #[serde(rename = "applicationCategory", default)]
    category: Option<String>,
    /// Who it is for, in the words of the country's board: "Everyone 10+", "PEGI 12".
    #[serde(rename = "contentRating", default)]
    content_rating: Option<String>,
    #[serde(default)]
    offers: Option<Vec<Offer>>,
}

#[derive(Deserialize)]
struct Named {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct Rated {
    #[serde(rename = "ratingValue", default)]
    value: Value,
    #[serde(rename = "ratingCount", default)]
    count: Value,
}

#[derive(Deserialize)]
struct Offer {
    #[serde(default)]
    price: Value,
    #[serde(rename = "priceCurrency", default)]
    currency: Option<String>,
}

/// A number the page may write as a number or as text.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// Only pictures Google Play itself serves, asked for at 512 across: the largest it
/// gives (asked for more, it sends 512). [Measured December 2026.]
fn own_picture(url: &str) -> Option<String> {
    let host = url.strip_prefix("https://")?.split('/').next()?;
    let own = host == "play-lh.googleusercontent.com";
    (own && !url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '?')).then(|| format!("{url}{SIZE}"))
}

impl GooglePlay {
    pub fn new(http: Arc<dyn Http>) -> GooglePlay {
        GooglePlay::with_site(http, PLAY)
    }

    pub fn with_site(http: Arc<dyn Http>, site: &str) -> GooglePlay {
        GooglePlay { http, site: site.trim_end_matches('/').to_string(), country: "US".to_string() }
    }

    /// Ask for the prices of this country (two letters, as in `CA`); anything that is
    /// not a country code leaves it as it was.
    pub fn in_country(mut self, code: &str) -> Self {
        if let Some(country) = crate::region::country(code) {
            self.country = country;
        }
        self
    }

    fn page(&self, key: &str) -> Result<String> {
        if !crate::model::valid_key(SourceKind::GooglePlay, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not an Android app's name")));
        }
        let url = format!("{}/store/apps/details?id={key}&hl=en&gl={}", self.site, self.country);
        match self.http.get(&url) {
            Ok(page) => Ok(page),
            Err(Error::NotFound(_)) | Err(Error::Status { .. }) => {
                Err(Error::NotFound(format!("Google Play has nothing called {key}.")))
            }
            Err(e) => Err(e),
        }
    }
}

/// The words of a name or of what was typed, without what stands between them: the
/// plus of "Disney+" and the dot of "Chess.com" kept both from being found. Without
/// accents, as they are typed ("pokemon go").
fn said(text: &str) -> Vec<String> {
    crate::absent::words(text)
}

/// The apps on Google Play that are known without asking it: package, name, and what
/// is said of it. The ones everyone expects (`essentials`), then the longer list.
fn known() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let expected = crate::essentials::all().iter().filter_map(|app| {
        let package = app.ids.iter().find_map(|id| id.strip_prefix("play:"))?;
        Some((package, app.name.as_str(), app.summary.as_str()))
    });
    let listed = include_str!("../../data/play.txt").lines().filter(|line| !line.starts_with('#'));
    expected.chain(listed.filter_map(|line| line.split_once(' ')).map(|(package, name)| (package, name.trim(), "")))
}

/// The names of the apps known to be on Google Play.
pub fn known_names() -> Vec<&'static str> {
    known().map(|(_, name, _)| name).collect()
}

/// The package of the app called exactly this, where it is a known one. Android's
/// other stores have an app under the same package.
pub fn package_of(name: &str) -> Option<&'static str> {
    named(name).map(|(package, _)| package)
}

/// The same, with the name as Crumpet Market's list writes it.
pub(crate) fn named(name: &str) -> Option<(&'static str, &'static str)> {
    let wanted = said(name).concat();
    known()
        .find(|(_, name, _)| !wanted.is_empty() && said(name).concat() == wanted)
        .map(|(package, name, _)| (package, name))
}

/// The apps on a page of Google Play that lists a category, in its order: each
/// app's name and picture. (Its stars are there too, but not how many gave them, so
/// they wait for the app's own page.)
fn listed_on(html: &str) -> Vec<AppSummary> {
    let mut apps: Vec<AppSummary> = Vec::new();
    for entry in html.split("href=\"/store/apps/details?id=").skip(1) {
        let Some(key) = entry.split('"').next().filter(|key| crate::model::valid_key(SourceKind::GooglePlay, key))
        else {
            continue;
        };
        let entry = entry.split("href=\"/store/apps/details?id=").next().unwrap_or(entry);
        // The texts between its tags, its name first.
        let texts: Vec<&str> = entry
            .split('>')
            .skip(1)
            .filter_map(|part| part.split('<').next())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .collect();
        let Some(name) = texts.first().map(|name| super::flathub::strip_html(name)) else { continue };
        if apps.iter().any(|seen| seen.id.key == key) || name.trim().is_empty() {
            continue;
        }
        let mut app = AppSummary::new(AppId::new(SourceKind::GooglePlay, key), name.trim().to_string());
        app.homepage = store_page(key);
        app.icon_url = entry
            .split("src=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .map(|url| url.split('=').next().unwrap_or(url))
            .and_then(own_picture);
        apps.push(app);
    }
    apps
}

impl Source for GooglePlay {
    fn kind(&self) -> SourceKind {
        SourceKind::GooglePlay
    }

    /// On Android, unless it is known to have no Google Play (or one switched off).
    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Android && platform.android.as_ref().and_then(|device| device.play) != Some(false)
    }

    /// Never asks Google: its search is closed to programs. The names everyone knows
    /// that are on Google Play are found in the list Crumpet Market carries.
    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let wanted = said(query);
        // A letter or two is a whole word: "x" is X, not Xbox.
        let fits = |name: &str| {
            let theirs = said(name);
            let has = |word: &String| match word.chars().count() {
                0..=2 => theirs.contains(word),
                _ => theirs.iter().any(|part| part.starts_with(word.as_str())),
            };
            !wanted.is_empty() && (wanted.iter().all(has) || theirs.concat() == wanted.concat())
        };
        Ok(known()
            .filter(|(_, name, _)| fits(name))
            .map(|(package, name, summary)| {
                let mut found = AppSummary::new(AppId::new(SourceKind::GooglePlay, package), name);
                found.summary = summary.to_string();
                found.homepage = store_page(package);
                found
            })
            .take(limit.max(1))
            .collect())
    }

    /// Google Play's own categories of this kind, from its pages that list them
    /// (which its `robots.txt` leaves open to programs; its search it does not).
    /// [Run against play.google.com/store/apps/category/VIDEO_PLAYERS: 31 apps.]
    fn lists_kind(&self, key: &str) -> bool {
        !crate::categories::map::names_under(&crate::categories::map::PLAY, crate::categories::map::play, key, None)
            .is_empty()
    }

    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        let ids =
            crate::categories::map::names_under(&crate::categories::map::PLAY, crate::categories::map::play, key, game);
        let read = |id: &str| {
            let url = format!("{}/store/apps/category/{id}?hl=en&gl={}", self.site, self.country);
            let mut listed = self.http.get(&url).map(|html| listed_on(&html)).unwrap_or_default();
            for app in &mut listed {
                crate::categories::map::file(app, [crate::categories::map::play(id)]);
            }
            listed
        };
        // Its page of all games holds about eighty, of every kind: where that is enough, the
        // sixteen others (some 2 MB each) are not asked for. On a phone with little
        // data or a slow line that is most of the wait.
        let (whole, kinds): (Vec<&str>, Vec<&str>) = ids.iter().partition(|id| **id == ALL_GAMES);
        let mut lists = super::read_lists(&whole, read);
        if lists.iter().map(|list| list.len()).sum::<usize>() < limit {
            lists.extend(super::read_lists(&kinds, read));
        }
        let mut apps: Vec<AppSummary> = Vec::new();
        for app in super::in_turn(lists) {
            if !apps.iter().any(|seen| seen.id == app.id) {
                apps.push(app);
            }
        }
        apps.truncate(limit);
        (!apps.is_empty()).then(|| super::Browsed { order: "As Google Play lists them".to_string(), apps })
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let page = self.page(key)?;
        let described = described(&page)
            .filter(|d| !d.name.trim().is_empty())
            .ok_or_else(|| Error::Parse(format!("Google Play's page for {key} could not be read.")))?;
        let mut app = AppSummary::new(AppId::new(SourceKind::GooglePlay, key), described.name.trim().to_string());
        app.author = described.author.map(|author| author.name.trim().to_string()).unwrap_or_default();
        app.summary = described.description.unwrap_or_default().trim().chars().take(160).collect();
        app.homepage = store_page(key);
        app.icon_url = described.image.as_deref().and_then(own_picture);
        crate::categories::map::file(&mut app, described.category.as_deref().map(crate::categories::map::play));
        if let Some(rated) = described.rating {
            let (stars, count) = (number(&rated.value).unwrap_or(0.0) as f32, number(&rated.count).unwrap_or(0.0));
            if count >= 5.0 && stars > 0.0 {
                // The average and the count, not how the stars are spread.
                app.rating =
                    Some(Rating { stars: stars.min(5.0), count: count.min(u32::MAX as f64) as u32, spread: [0; 5] });
            }
        }
        // Its age, for Family mode to go by; one rated 18 is for adults, as on Flathub.
        app.min_age = described
            .content_rating
            .as_deref()
            .and_then(|said| crate::parental::age_on_google_play(said, &self.country));
        app.adult = app.min_age.is_some_and(|age| age >= 18);
        // How many have installed it says more about an Android app than how many rated it.
        app.downloads = installs(&page);
        app.popularity = app.downloads.or(app.rating.map(|rating| rating.count as u64));
        app.price = described.offers.as_ref().and_then(|offers| offers.first()).and_then(|offer| {
            let hundredths = (number(&offer.price)? * 100.0).round();
            (hundredths >= 0.0)
                .then(|| crate::region::money(hundredths as u64, offer.currency.as_deref().unwrap_or("USD")))
        });
        Ok(app)
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.page(key).map(|page| kinds(&page)).unwrap_or_default()
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        self.page(key).map(|page| screenshots(&page)).unwrap_or_default()
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(at_length(&self.page(key)?))
    }

    /// Whether it has ads or sells things inside. (How many play it now, and when it
    /// came out, Google Play does not say.)
    fn standing(&self, key: &str, _: &str) -> crate::standing::Standing {
        let Ok(page) = self.page(key) else { return Default::default() };
        let inside = crate::standing::Inside {
            ads: earns_by(&page, "Contains ads"),           // (not shown)
            purchases: earns_by(&page, "In-app purchases"), // (not shown)
        };
        crate::standing::Standing { inside, ..Default::default() }
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some("Google Play")
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        // The page is read to know the app is there; a version is not on it.
        self.summary(key)?;
        Ok(vec![Release {
            version: "latest".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: "Get it on Google Play".to_string(),
                size: 0,
                url: store_page(key),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::StoreApp,
                    os: TargetOs::Known(Os::Android),
                    arch: TargetArch::Unknown,
                    libc: None,
                    tv: false,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            }],
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The home page's apps come from `essentials`, with no address of their pictures: each
    /// has to be known here, or its page of 1.3 MB is read for it. (After adding an app to a
    /// list, run scripts/play-icons.py.) Of the longer list, which only a search shows, a few
    /// have no page where the script was run.
    #[test]
    fn the_pictures_of_the_apps_on_home_are_known() {
        let ids = crate::essentials::all().iter().flat_map(|app| &app.ids);
        let without: Vec<&str> =
            ids.filter_map(|id| id.strip_prefix("play:")).filter(|app| !known_pictures().contains_key(app)).collect();
        assert!(without.is_empty(), "run scripts/play-icons.py: {without:?}");
        for (package, (picture, day)) in known_pictures() {
            assert!(crate::model::days_from_date(day).is_some(), "{package}: {day}");
            assert!(crate::model::valid_key(SourceKind::GooglePlay, package), "{package}");
            assert!(own_picture(&format!("{PICTURES}{picture}")).is_some_and(|url| url == picture_of(package)));
            assert!(picture.len() > 20 && picture.chars().all(|c| c.is_ascii_alphanumeric() || "-_/".contains(c)));
        }
        let after = |then| listed_after("org.mozilla.firefox", then);
        assert!(after(1_700_000_000) && !after(4_000_000_000) && !listed_after("org.example.moss", 0));
        // Two builds of one app can share a picture: either page then says where it is now.
        assert!(pictured(&picture_of("org.mozilla.firefox")).is_some());
        assert_eq!(pictured(&picture_of("org.example.moss")).as_deref(), Some("org.example.moss"));
        assert_eq!(pictured("https://play-lh.googleusercontent.com/another=s512"), None);
        assert_eq!(pictured("https://play.google.com/store/apps/details?id=org.example.moss&hl=en"), None);
    }

    /// Whatever letters stand before it, the figure beside "Downloads" is read.
    #[test]
    fn a_makers_name_in_any_letters_does_not_stop_the_page() {
        for padding in 0..8 {
            let maker = "株式会社ひかり".repeat(20);
            let page = format!("<a>{}{maker}</a><div><div>500K+</div><div>Downloads</div>", "x".repeat(padding));
            assert_eq!(installs(&page), Some(500_000), "{padding}");
        }
        assert_eq!(installs("<a>株式会社</a><div>Downloads</div>"), None);
    }
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Asked for nothing: the known apps are found without a request.
    struct Silent;
    impl Http for Silent {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }

        fn download(
            &self,
            url: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            self.get(url)
        }
    }

    #[test]
    fn a_known_app_is_found_whatever_marks_its_name_has() {
        let source = GooglePlay::new(Arc::new(Silent));
        let ids = |query: &str| -> Vec<String> {
            source.search(query, 8).unwrap().into_iter().map(|app| app.id.key).collect()
        };
        assert_eq!(ids("Disney+"), ["com.disney.disneyplus"]);
        assert_eq!(ids("chess.com"), ["com.chess"]);
        assert_eq!(ids("X"), ["com.twitter.android"]);
        assert_eq!(ids("duolingo"), ["com.duolingo"]);
        assert_eq!(package_of("termux"), Some("com.termux"));
        assert_eq!(package_of(""), None);
        // Every line of the list is an app, and none is on it twice.
        let mut packages: Vec<&str> = known().map(|(package, _, _)| package).collect();
        assert!(packages.iter().all(|key| crate::model::valid_key(SourceKind::GooglePlay, key)));
        let all = packages.len();
        packages.sort_unstable();
        packages.dedup();
        assert_eq!(packages.len(), all);
    }

    #[test]
    fn a_page_of_google_plays_that_lists_a_category_gives_each_apps_name_and_picture() {
        let html = r#"<a href="/store/apps/details?id=com.lemon.lvoverseas" jslog="1"><div><img src="https://play-lh.googleusercontent.com/M78H=s256" alt=""></div><span>CapCut - Video Editor</span><span>3.6</span><span>star</span></a>
            <a href="/store/apps/details?id=com.lemon.lvoverseas"><span>CapCut again</span></a>
            <a href="/store/apps/details?id=org.videolan.vlc"><img src="https://elsewhere.example/x.png"><span>VLC</span></a>"#;
        let apps = listed_on(html);
        assert_eq!(apps.len(), 2, "each app once");
        assert_eq!((apps[0].id.key.as_str(), apps[0].name.as_str()), ("com.lemon.lvoverseas", "CapCut - Video Editor"));
        assert_eq!(apps[0].icon_url.as_deref(), Some("https://play-lh.googleusercontent.com/M78H=s512"));
        assert_eq!(apps[1].icon_url, None, "only Google Play's own pictures");
        assert_eq!(apps[0].rating, None, "stars without how many gave them wait for the app's page");
    }

    /// Games are 17 lists: several are asked for at once, and still come in their order.
    #[test]
    fn the_lists_of_one_kind_are_read_together_and_kept_in_order() {
        #[derive(Default)]
        struct Site {
            now: AtomicUsize,
            most: AtomicUsize,
        }
        impl Http for Site {
            fn get(&self, url: &str) -> Result<String> {
                let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
                self.most.fetch_max(now, Ordering::SeqCst);
                let id = url.split("/category/").nth(1).and_then(|rest| rest.split('?').next()).unwrap_or_default();
                // The first asked for is the last to answer.
                std::thread::sleep(std::time::Duration::from_millis(if id == "GAME" { 200 } else { 20 }));
                self.now.fetch_sub(1, Ordering::SeqCst);
                Ok(format!(r#"<a href="/store/apps/details?id=org.example.{id}"><span>{id}</span></a>"#))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let site = Arc::new(Site::default());
        let games = GooglePlay::new(site.clone()).browse("games", None, 100).unwrap().apps;
        let names: Vec<&str> = games.iter().map(|game| game.name.as_str()).collect();
        let listed: Vec<&str> = crate::categories::map::PLAY
            .into_iter()
            .filter(|id| id.starts_with("GAME") && *id != "GAME_CASINO")
            .collect();
        assert_eq!(names, listed);
        let most = site.most.load(Ordering::SeqCst);
        assert!((2..=super::super::LISTS_AT_ONCE).contains(&most), "{most} at once");
    }

    /// [The shape is that of the pages of three games, read on 2026-12-24.]
    #[test]
    fn a_page_says_what_is_inside_its_kinds_its_pictures_and_more_of_it() {
        let shot = |name: &str, n: u8| {
            format!(
                r#"<button data-screenshot-index="0"><img src="https://play-lh.googleusercontent.com/{name}=w526-h296" srcset="https://play-lh.googleusercontent.com/{name}=w1052-h592 2x" class="T75of" alt="Screenshot {n} of 3" itemprop="image" /></button>"#
            )
        };
        let kind = |name: &str| {
            format!(
                r#"<div itemprop="genre"><div class="VfPpkd"></div><span aria-hidden="true">{name}</span><a href="/store/apps/category/GAME_BOARD" aria-label="{name}"></a></div>"#
            )
        };
        let page = [
            r#"<div><span class="UIuSk">In-app purchases</span></div><img src="https://play-lh.googleusercontent.com/icon=s48" alt="Icon image" />"#.to_string(),
            shot("one", 1),
            shot("two", 2),
            shot("one", 3),
            r#"<div class="bARER" data-g-id="description" inert>Roll &amp; run.<br><br>It says ><span>Contains ads</span> of another.</div>"#.to_string(),
            kind("Board"),
            kind("Turn-based RPG"),
            kind("Board"),
        ]
        .concat();
        assert!(earns_by(&page, "In-app purchases") && !earns_by(&page, "Contains ads"));
        assert_eq!(kinds(&page), ["Board", "Turn-based RPG"]);
        let at = |name: &str| format!("https://play-lh.googleusercontent.com/{name}=w1052-h592");
        assert_eq!(screenshots(&page), [at("one"), at("two")]);
        assert!(at_length(&page).unwrap().starts_with("Roll & run.\n\nIt says"));
        assert!(at_length("<html></html>").is_none() && kinds("").is_empty() && screenshots("").is_empty());
    }

    /// A few games are on its page of all games: the pages of each kind are left alone.
    #[test]
    fn the_page_of_all_games_is_the_only_one_read_where_it_holds_enough() {
        #[derive(Default)]
        struct Site(AtomicUsize);
        impl Http for Site {
            fn get(&self, _: &str) -> Result<String> {
                self.0.fetch_add(1, Ordering::SeqCst);
                let game =
                    |n| format!(r#"<a href="/store/apps/details?id=org.example.game{n}"><span>Game {n}</span></a>"#);
                Ok((0..20).map(game).collect())
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let site = Arc::new(Site::default());
        let play = GooglePlay::new(site.clone());
        assert_eq!(play.browse("games", None, 15).unwrap().apps.len(), 15);
        assert_eq!(site.0.load(Ordering::SeqCst), 1);
        play.browse("games", None, 21);
        assert!(site.0.load(Ordering::SeqCst) > 10, "and where it does not, all of them are");
    }

    #[test]
    fn a_device_without_google_play_is_offered_none_of_its_apps() {
        let play = GooglePlay::new(std::sync::Arc::new(crate::demo::DemoHttp));
        let mut phone = Platform::preset("android-arm64").unwrap();
        assert!(play.available_on(&phone), "where it was not asked, as before");
        phone.android = Some(crate::platform::AndroidDevice { play: Some(false), ..Default::default() });
        assert!(!play.available_on(&phone), "a plain Android, with no Google Play");
        phone.android = Some(crate::platform::AndroidDevice { play: Some(true), ..Default::default() });
        assert!(play.available_on(&phone));
    }

    #[test]
    fn installs_are_read_as_at_least_that_many() {
        let page = |figure: &str| format!("<div><i class='x'>info</i></div><div>{figure}</div><div>Downloads</div>");
        assert_eq!(installs(&page("500M+")), Some(500_000_000));
        assert_eq!(installs(&page("1B+")), Some(1_000_000_000));
        assert_eq!(installs(&page("10K+")), Some(10_000));
        assert_eq!(installs(&page("1,000+")), Some(1000));
        assert_eq!(installs(&page("many")), None);
        assert_eq!(installs("<div>no such label</div>"), None);
    }

    #[test]
    fn an_apps_age_is_its_rating_in_the_persons_country() {
        struct Page(&'static str);
        impl Http for Page {
            fn get(&self, _: &str) -> Result<String> {
                Ok(format!(
                    r#"<script type="application/ld+json">{{"@type":"SoftwareApplication","name":"Moss"{}}}</script>"#,
                    self.0
                ))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let age = |rating, country| {
            let play = GooglePlay::new(std::sync::Arc::new(Page(rating))).in_country(country);
            let app = play.summary("org.example.moss").unwrap();
            (app.min_age, app.adult)
        };
        assert_eq!(age(r#","contentRating":"Teen""#, "US"), (Some(13), false));
        assert_eq!(age(r#","contentRating":"Mature""#, "AU"), (Some(15), false));
        assert_eq!(age(r#","contentRating":"PEGI 18""#, "GB"), (Some(18), true));
        assert_eq!(age(r#","contentRating":"Unrated""#, "US"), (None, false));
        assert_eq!(age("", "US"), (None, false), "nothing said, nothing known");
    }

    #[test]
    fn only_a_description_of_an_app_is_read_and_only_googles_pictures() {
        let other = r#"<script type="application/ld+json" nonce="a">{"@type":"Organization","name":"Google"}</script>"#;
        let app =
            r#"<script type="application/ld+json" nonce="b">{"@type":"SoftwareApplication","name":"Thing"}</script>"#;
        assert_eq!(described(&format!("{other}{app}")).unwrap().name, "Thing");
        assert!(described(other).is_none() && described("<html></html>").is_none());
        assert!(described(r#"<script type="application/ld+json">not json</script>"#).is_none());
        assert_eq!(
            own_picture("https://play-lh.googleusercontent.com/abc").as_deref(),
            Some("https://play-lh.googleusercontent.com/abc=s512")
        );
        assert!(own_picture("https://play-lh.googleusercontent.com.example.org/abc").is_none());
        assert!(own_picture("https://example.org/play-lh.googleusercontent.com/abc").is_none());
    }
}
