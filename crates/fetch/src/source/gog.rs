//! GOG: games sold without copy protection, for Windows, macOS and Linux.
//!
//! * `GET https://catalog.gog.com/v1/catalog?query=like:...`   search, with price and rating
//! * `GET https://api.gog.com/products/<id>?expand=description,screenshots,downloads`
//! * `GET https://api.gog.com/products/<id>/prices?countryCode=US`
//! * `GET https://api.gog.com/v2/games/<id>`                    who made it
//! * `GET https://reviews.gog.com/v1/products/<id>/averageRating`
//! * `GET https://reviews.gog.com/v1/products/<id>/reviews`
//!
//! These are the services GOG's own website asks; they need no account. What is read
//! here was checked against the live services on 2026-11-23. A game is bought and
//! downloaded with the person's GOG account, so the store hands over to the game's
//! page on gog.com. Prices are those of the country the device is set to (see `region`).

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{AddsTo, AppId, AppSummary, Asset, Rating, Release, SourceKind};
use crate::platform::{Os, Platform};
use crate::ratings::Review;
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;

pub struct Gog {
    http: Arc<dyn Http>,
    os: Os,
    /// Whose prices to ask for.
    country: String,
    catalog: String,
    api: String,
    reviews: String,
    /// Where GOG lists each game's builds (see [`Gog::builds`]).
    content: String,
    /// The games the person's account owns (see `Catalog::set_gog_owned`).
    owned: Arc<std::sync::RwLock<Vec<u64>>>,
}

/// What is said of a GOG game that is made for Windows only, on Linux: the store
/// installs and starts it there itself, through Proton.
pub const ON_LINUX: &str = "Made for Windows: GOG has no Linux version of it. Once bought, it runs on Linux through Proton, which works for most games but not all.";

/// A game's page on gog.com, from the name GOG gives it in addresses.
pub fn store_page(slug: &str) -> String {
    format!("https://www.gog.com/en/game/{slug}")
}

/// A name as GOG writes them in addresses: small letters, digits and underscores.
pub fn slug_ok(slug: &str) -> bool {
    (1..=120).contains(&slug.len()) && slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// One version's notes in a game's changelog on GOG.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Entry {
    heading: String,
    version: String,
    /// `YYYY-MM-DD`, or empty where the heading gives no day.
    date: String,
    text: String,
}

/// A game's changelog as GOG gives it, one HTML text, read as one entry per version,
/// newest first. Each entry starts at a heading (`<h4>`) that names a version or a
/// day; a heading that names neither ("Additions", "<strong>Gameplay</strong>") is
/// part of the entry before it, not one of its own. The same version and day twice
/// (Cyberpunk 2077's changelog has 2.01 twice) is one entry.
fn changelog_entries(html: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for part in html.split("<h4>").skip(1) {
        let (heading, body) = part.split_once("</h4>").unwrap_or((part, ""));
        let heading = super::flathub::strip_html(heading).split_whitespace().collect::<Vec<_>>().join(" ");
        let (version, date) = (version_in(&heading), date_in(&heading));
        if version.is_empty() && date.is_empty() {
            if let Some(last) = entries.last_mut() {
                last.text.push_str(&format!("\n{heading}\n{}", super::flathub::strip_html(body)));
            }
            continue;
        }
        if entries.iter().any(|seen| seen.version == version && seen.date == date) {
            continue;
        }
        let heading = heading.trim_matches(|c: char| c == ':' || c.is_whitespace()).to_string();
        entries.push(Entry { heading, version, date, text: super::flathub::strip_html(body) });
    }
    for entry in &mut entries {
        let text: String = entry.text.trim().chars().take(1500).collect();
        entry.text = text;
    }
    entries
}

/// The version a changelog heading names: its first word of numbers and dots, with
/// one dot at least ("2.51", "1.6.3", "3.5.0.26"), and not a day written that way
/// ("26.11.2026").
fn version_in(heading: &str) -> String {
    heading
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ',')
        .map(|word| word.trim_start_matches(['v', 'V']))
        .find(|word| {
            let parts: Vec<&str> = word.split('.').collect();
            parts.len() >= 2
                && parts.iter().all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
                && !(parts.len() == 3 && parts[2].len() == 4)
        })
        .unwrap_or_default()
        .to_string()
}

/// The day a changelog heading names, as `YYYY-MM-DD`; empty where it names none.
/// Written every way GOG's makers write it: "Dec 8th 2026", "(March 27th, 2024)",
/// "(December, 24th 2020)", "(28 June 2021)", "OCTOBER 8TH, 2026", "26.11.2026".
fn date_in(heading: &str) -> String {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let lower = heading.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ',')
        .filter(|w| !w.is_empty())
        .collect();
    // "26.11.2026": day, month, year.
    for word in &words {
        let parts: Vec<&str> = word.split('.').collect();
        if let [day, month, year] = parts.as_slice() {
            if let (Ok(day), Ok(month), Ok(year)) = (day.parse::<u32>(), month.parse::<u32>(), year.parse::<u32>()) {
                if year.to_string().len() == 4 && (1..=12).contains(&month) && (1..=31).contains(&day) {
                    return format!("{year:04}-{month:02}-{day:02}");
                }
            }
        }
    }
    let year = words.iter().filter_map(|w| w.parse::<u32>().ok()).find(|y| (1990..=2100).contains(y));
    let month = words.iter().find_map(|w| {
        let letters: String = w.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        (letters.len() >= 3 && letters.len() == w.len())
            .then(|| MONTHS.iter().position(|m| letters.starts_with(m)))
            .flatten()
    });
    let day = words.iter().find_map(|w| {
        let digits: String = w.chars().take_while(|c| c.is_ascii_digit()).collect();
        let rest = &w[digits.len()..];
        let day = digits.parse::<u32>().ok()?;
        (!digits.is_empty()
            && digits.len() <= 2
            && matches!(rest, "" | "st" | "nd" | "rd" | "th")
            && (1..=31).contains(&day))
        .then_some(day)
    });
    match (year, month, day) {
        (Some(year), Some(month), Some(day)) => format!("{year:04}-{:02}-{day:02}", month + 1),
        _ => String::new(),
    }
}

/// Only pictures GOG itself serves, with or without the "https:" in front.
/// A picture of GOG's at the 639x361 GOG makes of it for a product card: `<hash>.png`
/// becomes `<hash>_product_card_v2_mobile_slider_639.jpg`. [Asked of
/// images.gog-statics.com for Cyberpunk 2077's wide cover on 2026-12-13: 639x361, 25 KB,
/// against 1600x740 and 2.2 MB as given.]
fn wide_card(url: &str) -> Option<String> {
    let (folder, file) = url.rsplit_once('/')?;
    let hash = file.split('.').next()?;
    (hash.len() >= 32 && hash.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("{folder}/{hash}_product_card_v2_mobile_slider_639.jpg"))
}

/// A line that says what the game is and then where it is sold ("The Witcher 3: Wild
/// Hunt, the RPG epic with …, is available on GOG.com!"): what the game is. The
/// Witcher 3's was the only line of its description that said so.
fn about_the_game(line: &str) -> String {
    const SOLD: &str = "is available on gog.com"; // (not shown)
    let lower = line.to_lowercase();
    match lower.rfind(SOLD) {
        // (Lowered text is cut where the line is: a letter whose lower case is
        // longer would move it, and the line is then left as it was.)
        Some(at) if lower.len() == line.len() && lower[at + SOLD.len()..].trim_matches(['!', '.', ' ']).is_empty() => {
            format!("{}.", line[..at].trim_end_matches([',', ' ']))
        }
        _ => line.to_string(),
    }
}

/// Is this line of a game's description GOG speaking of itself, not of the game:
/// rewards for playing through GOG GALAXY, "is available on GOG.com!", "we are part
/// of the CD PROJEKT family", an offer for pre-ordering? The Witcher 3's opened with
/// "Rewards for owning The Witcher 3 … in the Royal Palace in Vizima", which was its
/// summary. [Read from GOG for The Witcher 3, Cyberpunk 2077 and Heroes III on
/// 2026-12-14.]
fn promotion(line: &str) -> bool {
    let lower = line.to_lowercase();
    const SAID: [&str; 9] = [
        "gog galaxy",         // (not shown)
        "gog.com",            // (not shown)
        "rewards for owning", // (not shown)
        "your rewards",       // (not shown)
        "pre-order",          // (not shown)
        "cd projekt family",  // (not shown)
        "buying here",        // (not shown)
        "available on gog",   // (not shown)
        "also available!",    // (not shown)
    ];
    SAID.iter().any(|said| lower.contains(said))
}

fn own_picture(url: &str) -> Option<String> {
    let url = if url.starts_with("//") { format!("https:{url}") } else { url.to_string() };
    let host = url.strip_prefix("https://")?.split('/').next()?;
    let own = host == "images.gog.com"
        || host == "images.gog-statics.com"
        || (host.starts_with("images-") && host.ends_with(".gog-statics.com"));
    (own && !url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '?')).then_some(url)
}

#[derive(Deserialize)]
struct Found {
    #[serde(default, deserialize_with = "super::each")]
    products: Vec<Listed>,
    /// How many pages the list has; 0 where the answer does not say.
    #[serde(default)]
    pages: usize,
}

/// A game as the catalog lists it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    id: Value,
    #[serde(default)]
    title: Option<String>,
    /// Its name in addresses ("cyberpunk_2077").
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    developers: Option<Vec<String>>,
    #[serde(default)]
    publishers: Option<Vec<String>>,
    #[serde(default)]
    cover_vertical: Option<String>,
    /// The game's key art, wide (1600x740 for Heroes III): a game's picture as
    /// Steam's capsule is.
    #[serde(default)]
    cover_horizontal: Option<String>,
    #[serde(default)]
    price: Option<ListedPrice>,
    /// Out of fifty.
    #[serde(default)]
    reviews_rating: Option<f32>,
    #[serde(default)]
    reviews_count: Option<u32>,
    #[serde(default)]
    product_type: Option<String>,
    #[serde(default)]
    operating_systems: Option<Vec<String>>,
    /// What kind of game it is ("rpg") and what players say of it ("story-rich").
    #[serde(default)]
    genres: Vec<Filed>,
    #[serde(default)]
    tags: Vec<Filed>,
    /// What it offers ("Controller support", "Cloud saves"), by slug.
    #[serde(default)]
    features: Vec<Filed>,
    /// Who it is for, by each of the boards that rated it.
    #[serde(default, deserialize_with = "super::each")]
    ratings: Vec<AgeRating>,
}

/// One board's rating: "pegiRating", "esrbRating", "uskRating", "brRating" or GOG's own.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct AgeRating {
    name: String,
    /// An age, whichever board gives it (17 for the ESRB's Mature, 18 for its Adults Only).
    age_rating: Value,
}

impl AgeRating {
    fn age(&self) -> Option<u8> {
        let age = match &self.age_rating {
            Value::Number(age) => age.as_u64()?,
            Value::String(age) => age.trim().trim_end_matches('+').parse().ok()?,
            _ => return None,
        };
        (age <= 21).then_some(age.min(18) as u8)
    }
}

/// The youngest age a game is for: as the board of the person's country rates it, else
/// (no board known for it, or not rated by that one) as the strictest that did. And
/// whether it is for adults only, which the ESRB alone sets apart from Mature.
fn age_of(ratings: &[AgeRating], country: &str) -> (Option<u8>, bool) {
    let board = match country {
        "US" | "CA" | "MX" => "esrbRating",                            // (not shown)
        "DE" => "uskRating",                                           // (not shown)
        "BR" => "brRating",                                            // (not shown)
        code if crate::parental::PEGI.contains(&code) => "pegiRating", // (not shown)
        _ => "",
    };
    let by = |name: &str| ratings.iter().filter(|rating| rating.name == name).find_map(AgeRating::age);
    let age = by(board).or_else(|| ratings.iter().filter_map(AgeRating::age).max());
    (age, by("esrbRating") == Some(18)) // (not shown)
}

#[derive(Deserialize)]
struct Filed {
    slug: String,
    /// As GOG shows it, in the catalogue's language ("Roguelite").
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct ListedPrice {
    #[serde(rename = "final", default)]
    now: Option<String>,
    /// The usual price, and "-20%" where this one is a sale's.
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    discount: Option<String>,
}

/// What is off a listed price right now, where GOG says it is on sale.
fn listed_discount(price: &ListedPrice) -> Option<crate::model::Discount> {
    let percent: u8 =
        price.discount.as_deref()?.chars().filter(char::is_ascii_digit).collect::<String>().parse().ok()?;
    let was = price.base.as_deref().map(str::trim).filter(|base| !base.is_empty())?;
    (1..=100).contains(&percent).then(|| crate::model::Discount { percent, was: was.to_string() })
}

/// A game's own record.
#[derive(Deserialize)]
struct Product {
    id: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    content_system_compatibility: Option<Systems>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    images: Option<Images>,
    #[serde(default)]
    description: Option<Description>,
    #[serde(default)]
    screenshots: Option<Vec<Screenshot>>,
    #[serde(default)]
    downloads: Option<Downloads>,
    /// `game`, `pack` or `dlc`, as GOG writes them.
    #[serde(default)]
    game_type: Option<String>,
    #[serde(default)]
    links: Option<Links>,
}

#[derive(Deserialize, Default)]
struct Links {
    /// Where it is bought: for a game GOG sells only in a pack, the pack's
    /// checkout ("…/checkout/manual/cyberpunk_2077", for the game 1423049311).
    #[serde(default)]
    purchase_link: Option<String>,
}

#[derive(Deserialize, Default)]
struct Systems {
    #[serde(default)]
    windows: bool,
    #[serde(default)]
    osx: bool,
    #[serde(default)]
    linux: bool,
}

#[derive(Deserialize)]
struct Images {
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    logo2x: Option<String>,
}

#[derive(Deserialize)]
struct Description {
    #[serde(default)]
    lead: Option<String>,
    #[serde(default)]
    full: Option<String>,
}

#[derive(Deserialize)]
struct Screenshot {
    #[serde(default)]
    formatter_template_url: Option<String>,
}

#[derive(Deserialize)]
struct Downloads {
    #[serde(default)]
    installers: Vec<Installer>,
}

#[derive(Deserialize)]
struct Installer {
    #[serde(default)]
    os: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    total_size: u64,
}

#[derive(Deserialize)]
struct Average {
    #[serde(default)]
    value: f32,
    #[serde(default)]
    count: u32,
}

/// "$0.00" is free; anything else is shown as GOG wrote it.
fn price_text(price: &str) -> Option<String> {
    let price = price.trim();
    if price.is_empty() {
        return None;
    }
    let nothing = price.chars().filter(char::is_ascii_digit).all(|digit| digit == '0');
    Some(if nothing { "Free".to_string() } else { price.to_string() })
}

/// A product's number, what it costs, and the cut where it is on sale.
type Priced = (String, Option<String>, Option<crate::model::Discount>);

/// The price as shown, and the cut where it is on sale, from what GOG says it costs
/// and usually costs ("999 USD" and "149 USD" are cents and the money they are in).
fn price_and_cut(now: &str, usual: &str) -> (Option<String>, Option<crate::model::Discount>) {
    let cents = |text: &str| text.split(' ').next().and_then(|amount| amount.parse::<u64>().ok());
    let cut = (|| {
        let (now, usual, was) = (cents(now)?, cents(usual)?, cents_text(usual)?);
        (usual > now && usual > 0).then(|| {
            let percent = (((usual - now) * 100 + usual / 2) / usual).min(100) as u8;
            crate::model::Discount { percent, was }
        })
    })();
    (cents_text(now), cut)
}

/// "1499 USD", as the prices service writes it, is $14.99. The country's own money
/// comes first in its answer, so that is the one read.
fn cents_text(price: &str) -> Option<String> {
    let (amount, currency) = price.trim().split_once(' ')?;
    let cents: u64 = amount.parse().ok()?;
    let known = currency.len() == 3 && currency.chars().all(|c| c.is_ascii_uppercase());
    known.then(|| crate::region::money(cents, currency))
}

fn stars(out_of_five: f32, count: u32) -> Option<Rating> {
    (count >= 5 && out_of_five > 0.0).then_some(Rating { stars: out_of_five.min(5.0), count, spread: [0; 5] })
}

impl Listed {
    fn key(&self) -> Option<String> {
        let key = match &self.id {
            Value::String(text) => text.clone(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        crate::model::valid_key(SourceKind::Gog, &key).then_some(key)
    }

    /// The game as a list shows it, to someone in `country`.
    fn summary(&self, country: &str) -> Option<AppSummary> {
        let title = self.title.as_deref().map(str::trim).filter(|title| !title.is_empty())?;
        // Games and packs of them; an expansion needs its game and is found on its page.
        if self.product_type.as_deref().is_some_and(|kind| kind == "dlc" || kind == "extras") {
            return None;
        }
        let mut app = AppSummary::new(AppId::new(SourceKind::Gog, self.key()?), title.to_string());
        let first = |names: &Option<Vec<String>>| names.as_ref().and_then(|all| all.first().cloned());
        app.author = first(&self.developers).or_else(|| first(&self.publishers)).unwrap_or_default();
        app.price = self.price.as_ref().and_then(|price| price.now.as_deref()).and_then(price_text);
        app.discount = self.price.as_ref().and_then(listed_discount);
        // Its wide key art, at the 639 pixels a tile needs (GOG's own size of it),
        // else its upright cover.
        app.icon_url = self
            .cover_horizontal
            .as_deref()
            .and_then(own_picture)
            .and_then(|url| wide_card(&url))
            .or_else(|| self.cover_vertical.as_deref().and_then(own_picture));
        app.homepage = "https://www.gog.com/".to_string();
        (app.min_age, app.adult) = age_of(&self.ratings, country);
        app.categories = vec!["games"];
        // Its kind, from the genres GOG files it under.
        app.game_kind = self.genres.iter().find_map(|genre| crate::categories::map::gog(&genre.slug).game);
        // Played with a controller, as GOG files it: from a sofa with a gamepad.
        // [Read from GOG's catalogue answer for Cyberpunk 2077, saved 2026-12-13.]
        app.controls.gamepad = self.features.iter().any(|feature| feature.slug == "controller_support");
        // Its saves kept in GOG's cloud, as GOG files it.
        // [Read from GOG's catalogue answer for The Witcher 3, 2026-12-14.]
        app.cloud_saves = self.features.iter().any(|feature| feature.slug == "cloud_saves");
        // What the catalogue says of it, so its tile is not blank (the catalogue has
        // no description): as Steam's search says it, in GOG's terms.
        let on: Vec<&str> = self
            .operating_systems
            .iter()
            .flatten()
            .filter_map(|os| match os.as_str() {
                "windows" => Some("Windows"),
                "osx" => Some("macOS"),
                "linux" => Some("Linux"),
                _ => None,
            })
            .collect();
        let mut says = Vec::new();
        if !on.is_empty() {
            says.push(format!("On GOG for {}.", on.join(", ")));
        }
        if app.controls.gamepad {
            says.push("Plays fully with a controller.".to_string());
        }
        app.summary = says.join(" ");
        if let Some(rating) = stars(self.reviews_rating.unwrap_or(0.0) / 10.0, self.reviews_count.unwrap_or(0)) {
            app.rating = Some(rating);
            app.popularity = Some(rating.count as u64);
            // (For its tile in "Continue playing", known from the library alone.)
            crate::merge::note_rating(&app.id, &rating);
        }
        Some(app)
    }
}

impl Product {
    /// GOG's description as lines a person would read. GOG opens many of them with
    /// the small print of an offer ("*One-time discount is valid only for …", "*
    /// Exclusive Digital Comic … is available in English only.") and leaves in the
    /// names of pieces it fills in on its own page ("product_feature_1423049311"):
    /// neither says what the game is, and the first was shown as the game's summary.
    /// [Seen on Cyberpunk 2077's two listings, 2026-12-12; other games' small print
    /// may be worded otherwise and stay.]
    fn lines(html: &str) -> Vec<String> {
        // Each block on a line of its own before the tags go, so that a footnote
        // and the paragraph after it are two lines.
        let mut spaced = html.to_string();
        for tag in ["<p", "</p>", "<br", "<hr", "<li", "</li>", "<h1", "<h2", "<h3", "<h4", "</ul>"] {
            spaced = spaced.replace(tag, &format!("\n{tag}"));
        }
        super::flathub::strip_html(&spaced)
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .map(|line| about_the_game(&line))
            .filter(|line| {
                let said = line.trim_start_matches(['•', '-', ' ']);
                let key = said.strip_prefix("product_feature_").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
                !said.is_empty() && !said.starts_with('*') && !key && !promotion(said)
            })
            .collect()
    }

    fn about(&self) -> Option<String> {
        let description = self.description.as_ref()?;
        let html = description.full.as_deref().or(description.lead.as_deref())?;
        let text = Self::lines(html).join("\n");
        (!text.trim().is_empty()).then(|| text.trim().to_string())
    }

    /// The game in a line: the first thing its description says that is a sentence
    /// about it, not small print and not a heading.
    fn lead(&self) -> String {
        self.opening(160)
    }

    /// The same, with as much of what follows as goes in so many letters, for a card
    /// that has room for more than a line.
    fn opening(&self, most: usize) -> String {
        let description = self.description.as_ref();
        let from =
            |html: Option<&str>| Self::lines(html.unwrap_or("")).into_iter().find(|line| line.chars().count() >= 30);
        let line = from(description.and_then(|d| d.lead.as_deref()))
            .or_else(|| from(description.and_then(|d| d.full.as_deref())))
            .unwrap_or_default();
        let line = line.trim_start_matches(['•', ' ']);
        if line.chars().count() <= most {
            return line.to_string();
        }
        // (Cut at a word, and said to be cut: at a set length it read "dynamic and tac".)
        let mut cut = String::new();
        for word in line.split_whitespace() {
            if cut.chars().count() + word.chars().count() + 1 > most.saturating_sub(2) {
                break;
            }
            if !cut.is_empty() {
                cut.push(' ');
            }
            cut.push_str(word);
        }
        format!("{}…", cut.trim_end_matches([',', ';', ':', '.']))
    }

    fn systems(&self) -> Vec<Os> {
        let on = self.content_system_compatibility.as_ref();
        let mut systems = Vec::new();
        if on.is_some_and(|s| s.windows) {
            systems.push(Os::Windows);
        }
        if on.is_some_and(|s| s.osx) {
            systems.push(Os::MacOs);
        }
        if on.is_some_and(|s| s.linux) {
            systems.push(Os::Linux);
        }
        systems
    }
}

impl Gog {
    /// Each build of the game GOG publishes for Windows (the system every game has a
    /// build for), as `(version, YYYY-MM-DD)`. Empty when GOG does not answer.
    fn builds(&self, key: &str) -> Vec<(String, String)> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Builds {
            items: Vec<Build>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Build {
            version_name: String,
            date_published: String,
        }
        let url = format!("{}/products/{key}/os/windows/builds?generation=2", self.content);
        let Some(builds) = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Builds>(&text).ok()) else {
            return Vec::new();
        };
        builds
            .items
            .into_iter()
            .filter(|build| !build.version_name.trim().is_empty())
            .filter_map(|build| {
                Some((build.version_name.trim().to_string(), build.date_published.get(..10)?.to_string()))
            })
            .collect()
    }

    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Gog {
        let (catalog, api, reviews) =
            ("https://catalog.gog.com/v1", "https://api.gog.com", "https://reviews.gog.com/v1");
        Gog::with_apis(http, platform, catalog, api, reviews)
    }

    pub fn with_apis(http: Arc<dyn Http>, platform: &Platform, catalog: &str, api: &str, reviews: &str) -> Gog {
        let tidy = |address: &str| address.trim_end_matches('/').to_string();
        Gog {
            http,
            os: platform.os,
            country: "US".to_string(),
            catalog: tidy(catalog),
            api: tidy(api),
            reviews: tidy(reviews),
            content: "https://content-system.gog.com".to_string(),
            owned: Default::default(),
        }
    }

    /// Share the catalog's list of the games the person's account owns.
    pub fn owned_by(mut self, owned: Arc<std::sync::RwLock<Vec<u64>>>) -> Self {
        self.owned = owned;
        self
    }

    /// Ask for the prices of this country (two letters, as in `CA`); anything that is
    /// not a country code leaves it as it was.
    pub fn in_country(mut self, code: &str) -> Self {
        if let Some(country) = crate::region::country(code) {
            self.country = country;
        }
        self
    }

    /// Is a game the catalog lists made for this system? One that does not say is kept.
    fn made_for_here(&self, listed: &Listed) -> bool {
        let named = match self.os {
            Os::Windows => "windows",
            Os::MacOs => "osx",
            _ => "linux",
        };
        listed.operating_systems.as_ref().is_none_or(|all| {
            all.is_empty()
                || all.iter().any(|os| os == named)
                // A Windows game is offered on Linux too, as Steam's are: once
                // bought it runs there through Proton (see `ON_LINUX`).
                || (self.os == Os::Linux && all.iter().any(|os| os == "windows"))
        })
    }

    /// The game as the catalog lists it, which is where its genres and tags are.
    /// The catalog cannot be asked for a game by its number, so it is asked for
    /// the game's title and the one with that number is picked out.
    fn listed(&self, key: &str) -> Option<Listed> {
        let title = self.lookup(key).ok()?.title?;
        let url = format!(
            "{}/catalog?limit=8&query=like:{}&order=desc:score&productType=in:game,pack&countryCode={}&locale=en-US&currencyCode={}",
            self.catalog,
            url_encode(title.trim()),
            self.country,
            crate::region::currency_of(&self.country)
        );
        let found: Found = serde_json::from_str(&self.http.get(&url).ok()?).ok()?;
        found.products.into_iter().find(|listed| listed.key().as_deref() == Some(key))
    }

    /// The price of the pack a game is sold in (see `prices`): the catalogue's entry
    /// for the address its own record says it is bought at.
    fn pack_price(&self, key: &str) -> Option<(String, Option<crate::model::Discount>)> {
        let pack = self.pack_of(&self.lookup(key).ok()?)?;
        let price = pack.price.as_ref()?;
        Some((price.now.as_deref().and_then(price_text)?, listed_discount(price)))
    }

    /// The pack a game is sold as, as the catalogue lists it, where it is sold only
    /// so (see `prices`): `None` for a game sold as itself.
    fn pack_of(&self, product: &Product) -> Option<Listed> {
        let bought = product.links.as_ref()?.purchase_link.as_deref()?;
        let slug = bought.trim_end_matches('/').rsplit('/').next().filter(|slug| slug_ok(slug))?;
        if product.slug.as_deref() == Some(slug) {
            return None;
        }
        let title = product.title.as_deref()?.trim();
        let url = format!(
            "{}/catalog?limit=20&query=like:{}&productType=in:game,pack&countryCode={}&locale=en-US&currencyCode={}",
            self.catalog,
            url_encode(title),
            self.country,
            crate::region::currency_of(&self.country)
        );
        let found: Found = serde_json::from_str(&self.http.get(&url).ok()?).ok()?;
        found.products.into_iter().find(|listed| listed.slug.as_deref() == Some(slug))
    }

    /// What GOG's buyers think of this product.
    fn average_of(&self, key: &str) -> Option<Rating> {
        let text = self.http.get(&format!("{}/products/{key}/averageRating", self.reviews)).ok()?;
        let average: Average = serde_json::from_str(&text).ok()?;
        stars(average.value, average.count)
    }

    /// The prices of these products by their own numbers, in as few requests as it takes.
    fn prices_named(&self, keys: &[&String]) -> Vec<Priced> {
        let mut found = Vec::new();
        for some in keys.chunks(50) {
            let numbers = some.iter().map(|key| key.as_str()).collect::<Vec<_>>().join(",");
            let asked = format!("{}/products/prices?ids={numbers}&countryCode={}", self.api, self.country);
            let Ok(answer) = self.http.get(&asked).map(|text| serde_json::from_str::<Value>(&text)) else { continue };
            let Some(items) = answer.ok().and_then(|answer| answer.pointer("/_embedded/items").cloned()) else {
                continue;
            };
            for item in items.as_array().into_iter().flatten() {
                let Some(id) = item.pointer("/_embedded/product/id").and_then(Value::as_u64).map(|id| id.to_string())
                else {
                    continue;
                };
                if !some.iter().any(|key| **key == id) {
                    continue;
                }
                let price = item.pointer("/_embedded/prices/0");
                let said = |name: &str| price.and_then(|price| price.get(name)).and_then(Value::as_str).unwrap_or("");
                let (shown, cut) = price_and_cut(said("finalPrice"), said("basePrice"));
                found.push((id, shown, cut));
            }
        }
        found
    }

    fn lookup(&self, key: &str) -> Result<Product> {
        if !crate::model::valid_key(SourceKind::Gog, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not a GOG product number")));
        }
        let url = format!("{}/products/{key}?expand=description,screenshots,downloads", self.api);
        let nothing = || Error::NotFound(format!("GOG has nothing under number {key}."));
        let text = match self.http.get(&url) {
            Ok(text) => text,
            Err(Error::NotFound(_)) | Err(Error::Status { .. }) => return Err(nothing()),
            Err(e) => return Err(e),
        };
        let product: Product = serde_json::from_str(&text)?;
        (product.id.to_string() == key).then_some(product).ok_or_else(nothing)
    }
}

/// GOG's genres for a kind of game, by the slugs its catalogue filters on (its
/// top-level genres, and the narrower ones beneath them that answered on 2026-12-02 and, for those Crumpet Market got later,
/// on 2026-12-28).
fn genres_of_kind(kind: &str) -> &'static [&'static str] {
    match kind {
        "action" => &["action"],
        "adventure" => &["adventure"],
        "arcade" => &["arcade", "platformer"],
        "puzzle" => &["puzzle"],
        "board" => &["card-game"],
        "rpg" => &["rpg"],
        "shooter" => &["shooter"],
        "strategy" => &["strategy"],
        "simulation" => &["simulation", "managerial"],
        "racing" => &["racing"],
        "sports" => &["sports"],
        "fighting" => &["fighting"],
        "horror" => &["horror"],
        "survival" => &["survival"],
        "novel" => &["visual-novel"],
        "kids" => &["educational"],
        _ => &[],
    }
}

impl Gog {
    /// GOG's best sellers that run here, in any of these genres (or all of them,
    /// with none named), leaving out the game `except`.
    fn bestselling(&self, genres: &[&str], except: Option<&str>, limit: usize) -> Vec<AppSummary> {
        let genres = if genres.is_empty() { String::new() } else { format!("&genres=in:{}", genres.join(",")) };
        let url = format!(
            "{}/catalog?limit={}{genres}&order=desc:bestselling&productType=in:game,pack&countryCode={}&locale=en-US&currencyCode={}",
            self.catalog,
            (limit * 3).clamp(3, 48),
            self.country,
            crate::region::currency_of(&self.country)
        );
        let found = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Found>(&text).ok());
        found
            .map(|found| found.products)
            .unwrap_or_default()
            .iter()
            .filter(|listed| self.made_for_here(listed) && (except.is_none() || listed.key().as_deref() != except))
            .filter_map(|listed| listed.summary(&self.country))
            .take(limit)
            .collect()
    }
}

/// GOG's lists for the end of the home page, each with its order and what its
/// catalog is asked: its best sellers (after the home page's own row of them), those
/// of each of its genres, what is new, and what is discounted.
const SHELVES: [(crate::shelves::Shelf, &str, &str); 11] = {
    use crate::shelves::Shelf;
    const fn genre(key: &'static str, title: &'static str, asked: &'static str) -> (Shelf, &'static str, &'static str) {
        (Shelf { key, title, per: 48, first: 1 }, "desc:bestselling", asked)
    }
    [
        (Shelf { key: "top", title: "Best sellers on GOG", per: 48, first: 2 }, "desc:bestselling", ""),
        genre("rpg", "Role-playing games selling well on GOG", "&genres=in:rpg"),
        genre("strategy", "Strategy games selling well on GOG", "&genres=in:strategy"),
        (Shelf { key: "new", title: "New on GOG", per: 48, first: 1 }, "desc:releaseDate", ""),
        genre("action", "Action games selling well on GOG", "&genres=in:action"),
        genre("adventure", "Adventure games selling well on GOG", "&genres=in:adventure"),
        (
            Shelf { key: "sale", title: "Discounted on GOG", per: 48, first: 1 },
            "desc:bestselling",
            "&discounted=eq:true",
        ),
        genre("simulation", "Simulation games selling well on GOG", "&genres=in:simulation"),
        genre("shooter", "Shooters selling well on GOG", "&genres=in:shooter"),
        genre("racing", "Racing games selling well on GOG", "&genres=in:racing"),
        genre("sports", "Sports games selling well on GOG", "&genres=in:sports"),
    ]
};

impl Source for Gog {
    fn kind(&self) -> SourceKind {
        SourceKind::Gog
    }

    /// GOG sells for all three; each game says which of them it runs on.
    fn available_on(&self, platform: &Platform) -> bool {
        match platform.os {
            Os::Windows | Os::MacOs => true,
            // GOG's Linux games are built for x86_64, and its Windows games run through
            // Proton only on an x86 processor: on another (arm64) nothing of it runs.
            // (Nor on Ubuntu Touch, whose image for PCs has such a processor.)
            Os::Linux => {
                let touch = platform.linux.as_ref().is_some_and(|linux| linux.ubuntu_touch);
                platform.arch == crate::platform::Arch::X86_64 && !touch
            }
            _ => false,
        }
    }

    fn readable_on(&self, _: &Platform) -> bool {
        true
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        if query.trim().chars().count() < 2 {
            return Ok(Vec::new());
        }
        let url = format!(
            "{}/catalog?limit={}&query=like:{}&order=desc:score&productType=in:game,pack&countryCode={}&locale=en-US&currencyCode={}",
            self.catalog,
            limit.clamp(1, 48),
            url_encode(query.trim()),
            self.country,
            crate::region::currency_of(&self.country)
        );
        let found: Found = serde_json::from_str(&self.http.get(&url)?)?;
        // Only what is made for this system, as with Steam: a Windows game is not
        // offered where nothing here would run it.
        Ok(found
            .products
            .iter()
            .filter(|listed| self.made_for_here(listed))
            .filter_map(|listed| listed.summary(&self.country))
            .take(limit.max(1))
            .collect())
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.listed(key)
            .map(|game| game.genres.iter().chain(&game.tags).map(|f| f.slug.clone()).collect())
            .unwrap_or_default()
    }

    /// Its genres and its tags as GOG names them, genres first: from the game's own
    /// record (`v2/games`), which every product has; else from the catalogue, which
    /// leaves some out (The Witcher 3's Complete Edition, 1207664663). [Both read on
    /// 2026-12-14: "Role-playing", "Adventure", "Fantasy", then "Story Rich"…]
    fn shown_tags(&self, key: &str) -> Vec<String> {
        #[derive(Deserialize)]
        struct Game {
            #[serde(rename = "_embedded", default)]
            embedded: Embedded,
        }
        #[derive(Deserialize, Default)]
        struct Embedded {
            #[serde(default)]
            tags: Vec<Named>,
            #[serde(default)]
            properties: Vec<Named>,
        }
        #[derive(Deserialize)]
        struct Named {
            #[serde(default)]
            name: String,
        }
        if crate::model::valid_key(SourceKind::Gog, key) {
            let own = self
                .http
                .get(&format!("{}/v2/games/{key}?locale=en-US", self.api))
                .ok()
                .and_then(|text| serde_json::from_str::<Game>(&text).ok())
                .map(|game| {
                    game.embedded
                        .tags
                        .into_iter()
                        .chain(game.embedded.properties)
                        .map(|named| named.name)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let own: Vec<String> = own.into_iter().filter(|name| !name.trim().is_empty()).collect();
            if !own.is_empty() {
                return own;
            }
        }
        self.listed(key)
            .map(|game| {
                game.genres
                    .iter()
                    .chain(&game.tags)
                    .map(|f| if f.name.trim().is_empty() { f.slug.clone() } else { f.name.clone() })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn lists_kind(&self, key: &str) -> bool {
        key == "games"
    }

    /// GOG's best sellers that run here, of a kind of game (its genres) or of every
    /// kind. [Run against catalog.gog.com with `genres=in:racing`: 97 games.]
    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        if key != "games" {
            return None;
        }
        let genres: &[&str] = match game {
            None => &[],
            Some(kind) => match genres_of_kind(kind) {
                [] => return None,
                genres => genres,
            },
        };
        let apps = self.bestselling(genres, None, limit);
        (!apps.is_empty()).then(|| super::Browsed { order: "Best sellers on GOG".to_string(), apps })
    }

    /// The best of the 48 best-selling games GOG files under a tag. It is asked by the
    /// tag's slug ("hack-and-slash"), several being any of them, and answers one it does
    /// not know with nothing. [Run against catalog.gog.com on 2026-12-26 with nine tags;
    /// a made-up one found no games.]
    fn filed_under(&self, tag: &str, limit: usize) -> Vec<AppSummary> {
        let slugs: Vec<String> = crate::tagged::words_for(tag)
            .iter()
            .map(|word| word.replace(' ', "-"))
            .filter(|slug| !slug.is_empty() && slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            .collect();
        if slugs.is_empty() {
            return Vec::new();
        }
        let url = format!(
            "{}/catalog?limit=48&tags=in:{}&order=desc:bestselling&productType=in:game,pack&countryCode={}&locale=en-US&currencyCode={}",
            self.catalog,
            slugs.join(","),
            self.country,
            crate::region::currency_of(&self.country)
        );
        let found = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Found>(&text).ok());
        let games = found.map(|found| found.products).unwrap_or_default();
        let found: Vec<(f32, AppSummary)> = games
            .iter()
            .filter(|listed| self.made_for_here(listed))
            .filter_map(|listed| listed.summary(&self.country))
            .map(|app| {
                let (liked, count) = app.rating.map_or((0.0, 0), |rating| (rating.stars / 5.0, rating.count));
                // (Its tags come in no order that says which fits best.)
                (crate::tagged::worth(None, liked, count, 5_000), app)
            })
            .collect();
        let mut best = crate::tagged::best_first(found);
        best.truncate(limit);
        best
    }

    fn shelves(&self) -> Vec<crate::shelves::Shelf> {
        SHELVES.iter().map(|(shelf, _, _)| *shelf).collect()
    }

    /// A page of one of GOG's lists of what runs here, 48 at a time, from its
    /// catalog. [Run against catalog.gog.com on 2026-12-12: its genres are the eight
    /// below; 35 pages of role-playing games newest first, 125 of discounted ones.]
    fn shelf(&self, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
        let Some((shelf, order, asked)) = SHELVES.iter().find(|(shelf, ..)| shelf.key == key) else { return Ok(None) };
        let url = format!(
            "{}/catalog?limit={}&order={order}&productType=in:game,pack&countryCode={}&locale=en-US&currencyCode={}&page={page}{asked}",
            self.catalog,
            shelf.per,
            self.country,
            crate::region::currency_of(&self.country),
        );
        let found: Found = serde_json::from_str(&self.http.get(&url)?)?;
        if found.products.is_empty() || (found.pages > 0 && page > found.pages) {
            return Ok(None);
        }
        let last = found.pages > 0 && page >= found.pages;
        let kind = crate::categories::GAME_KINDS.iter().find(|k| k.key == key).map(|k| k.key);
        let apps = found
            .products
            .iter()
            .filter(|listed| self.made_for_here(listed))
            .filter_map(|listed| listed.summary(&self.country))
            .map(|mut app| {
                app.game_kind = app.game_kind.or(kind);
                app
            })
            .collect();
        Ok(Some((apps, last)))
    }

    /// GOG's best-selling games of the same kind: the first two genres it files
    /// the game under. [Run against catalog.gog.com with `genres=in:rpg`.]
    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        let Some(game) = self.listed(key) else { return Vec::new() };
        let plain = |filed: &&Filed| {
            !filed.slug.is_empty() && filed.slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        };
        let genres: Vec<&str> = game.genres.iter().filter(plain).take(2).map(|f| f.slug.as_str()).collect();
        if genres.is_empty() {
            return Vec::new();
        }
        self.bestselling(&genres, Some(key), limit)
    }

    /// Fifty at a time: GOG lists the prices of many games in one answer, each with
    /// its number, and leaves out a number it sells nothing under. [Run against
    /// api.gog.com on 2026-12-06 with three numbers, one unknown.]
    fn prices(&self, keys: &[String]) -> Vec<Priced> {
        let keys: Vec<&String> =
            keys.iter().filter(|key| !key.is_empty() && key.chars().all(|c| c.is_ascii_digit())).collect();
        let mut found = self.prices_named(&keys);
        // A game GOG sells only as a pack has no price of its own ("PRICES_NOT_FOUND"):
        // Cyberpunk 2077's game is 1423049311, what is bought is the pack 2093619782.
        // Its price is the pack's, found in the catalogue by the address it is bought
        // at. A few at most: each is two more requests. [Run against api.gog.com and
        // catalog.gog.com for Cyberpunk 2077 on 2026-12-14.]
        let unpriced: Vec<&String> = keys
            .iter()
            .filter(|key| !found.iter().any(|(id, price, _)| id == **key && price.is_some()))
            .copied()
            .collect();
        for key in unpriced.into_iter().take(3) {
            if let Some((price, cut)) = self.pack_price(key) {
                found.retain(|(id, ..)| id != key);
                found.push((key.clone(), Some(price), cut));
            }
        }
        found
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let product = self.lookup(key)?;
        let mut app = AppSummary::new(
            AppId::new(SourceKind::Gog, key),
            product.title.clone().unwrap_or_default().trim().to_string(),
        );
        app.summary = product.lead();
        app.categories = vec!["games"];
        let slug = product.slug.as_deref().filter(|slug| slug_ok(slug));
        app.homepage = slug.map(store_page).unwrap_or_else(|| "https://www.gog.com/".to_string());
        let images = product.images.as_ref();
        // Its logo, which is kept large too (see `icons::larger`), before its
        // 128-pixel icon: a game is shown as large as a TV's screen is wide.
        app.icon_url = images
            .and_then(|i| i.logo2x.as_deref().and_then(own_picture))
            .or_else(|| images.and_then(|i| i.icon.as_deref().and_then(own_picture)));
        app.version = product.downloads.as_ref().and_then(|d| self.version_here(&d.installers));
        let systems = product.systems();
        if self.os == Os::Linux && systems.contains(&Os::Windows) && !systems.contains(&Os::Linux) {
            app.warning = Some(ON_LINUX.to_string());
        }
        // Who made it, the price and what people think of it are kept elsewhere; a
        // page without them is still a page.
        #[derive(Deserialize)]
        struct Game {
            #[serde(rename = "_embedded")]
            embedded: Makers,
        }
        #[derive(Deserialize)]
        struct Makers {
            #[serde(default)]
            developers: Vec<Named>,
            #[serde(default)]
            publisher: Option<Named>,
            /// The rest of what it holds, for its age ratings.
            #[serde(flatten)]
            rest: std::collections::HashMap<String, Value>,
        }
        #[derive(Deserialize)]
        struct Named {
            #[serde(default)]
            name: String,
        }
        let mut ages = Vec::new();
        let game = self.http.get(&format!("{}/v2/games/{key}", self.api));
        if let Some(makers) = game.ok().and_then(|text| serde_json::from_str::<Game>(&text).ok()) {
            let developer = makers.embedded.developers.into_iter().map(|d| d.name).find(|name| !name.trim().is_empty());
            app.author = developer.or_else(|| makers.embedded.publisher.map(|p| p.name)).unwrap_or_default();
            // [That the ratings stand here as `esrbRating: {ageRating: 17}` is how GOG's
            // website used them; not seen in an answer of today. Where they do not, the
            // catalogue's are used, below.]
            ages = (makers.embedded.rest.iter())
                .filter(|(name, _)| name.ends_with("Rating")) // (not shown)
                .filter_map(|(name, said)| {
                    let rating = AgeRating {
                        name: name.clone(),
                        age_rating: said.get("ageRating").cloned().unwrap_or_default(),
                    };
                    rating.age().is_some().then_some(rating)
                })
                .collect();
        }
        #[derive(Deserialize)]
        struct Prices {
            #[serde(rename = "_embedded")]
            embedded: Embedded,
        }
        #[derive(Deserialize)]
        struct Embedded {
            #[serde(default)]
            prices: Vec<Price>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Price {
            #[serde(default)]
            final_price: String,
            #[serde(default)]
            base_price: String,
        }
        let prices = self.http.get(&format!("{}/products/{key}/prices?countryCode={}", self.api, self.country));
        let price = prices
            .ok()
            .and_then(|text| serde_json::from_str::<Prices>(&text).ok())
            .and_then(|prices| prices.embedded.prices.into_iter().next());
        if let Some(price) = price {
            (app.price, app.discount) = price_and_cut(&price.final_price, &price.base_price);
        }
        // A game sold only as a pack is rated, and priced, as the pack is on its store
        // page and in a search: Cyberpunk 2077's game had 4.7 from 34k on its page
        // where the search said the pack's 3.8 from 20k. [Run against GOG for
        // Cyberpunk 2077, 1423049311 and 2093619782, on 2026-12-14.]
        let pack = (product.game_type.as_deref() == Some("game")).then(|| self.pack_of(&product)).flatten();
        let rated = pack.as_ref().and_then(Listed::key).unwrap_or_else(|| key.to_string());
        if let Some(pack) = &pack {
            if app.price.is_none() {
                app.price = pack.price.as_ref().and_then(|price| price.now.as_deref()).and_then(price_text);
                app.discount = pack.price.as_ref().and_then(listed_discount);
            }
        }
        // Its age, for Family mode to go by: from its own record, or as the catalogue
        // lists it (or the pack it is sold in).
        if ages.is_empty() {
            ages = pack.or_else(|| self.listed(key)).map(|listed| listed.ratings).unwrap_or_default();
        }
        (app.min_age, app.adult) = age_of(&ages, &self.country);
        if let Some(rating) = self.average_of(&rated) {
            app.rating = Some(rating);
            app.popularity = Some(rating.count as u64);
            crate::merge::note_rating(&app.id, &rating);
        }
        Ok(app)
    }

    /// Nothing at GOG says of many games at once how they are played or rated: what is
    /// noted here is each game's rating, asked one game after another, so for the first
    /// ten only. A game sold only as a pack has the pack's, as on its page.
    fn note_controls(&self, keys: &[String]) -> usize {
        let noted = keys.iter().take(10).filter(|key| {
            let Ok(product) = self.lookup(key) else { return false };
            let pack = (product.game_type.as_deref() == Some("game")).then(|| self.pack_of(&product)).flatten();
            let rated = pack.as_ref().and_then(Listed::key).unwrap_or_else(|| key.to_string());
            let rating = self.average_of(&rated);
            if let Some(rating) = &rating {
                crate::merge::note_rating(&AppId::new(SourceKind::Gog, key.as_str()), rating);
            }
            rating.is_some()
        });
        noted.count()
    }

    /// Fifty at a time, from GOG's public listing (see `gog_titles`).
    fn art(&self, keys: &[String]) -> Vec<(String, String)> {
        let ids: Vec<u64> = keys.iter().filter_map(|key| key.parse().ok()).collect();
        let known = crate::gog_titles::names(self.http.as_ref(), &ids);
        known.into_iter().filter(|one| !one.picture.is_empty()).map(|one| (one.id.to_string(), one.picture)).collect()
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some("GOG")
    }

    /// What changed in each version of the game, as its makers wrote it for GOG: the
    /// game's changelog, newest first, as news of the "Update" sort. GOG has no
    /// announcements of its own for a game; its changelog is what it says of one.
    /// Asked for on its own (`expand=changelog` only): Cyberpunk 2077's is 260 KB.
    /// A version whose heading gives no day is dated from GOG's list of the game's
    /// builds, asked only then. [Run against api.gog.com and content-system.gog.com,
    /// 2026-12-12: Cyberpunk 2077, Stardew Valley, Hollow Knight, The Witcher 2 and 3.]
    fn news(&self, key: &str) -> Vec<crate::model::News> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Changes {
            id: u64,
            slug: Option<String>,
            changelog: Option<String>,
            game_type: Option<String>,
        }
        if !crate::model::valid_key(SourceKind::Gog, key) {
            return Vec::new();
        }
        let url = format!("{}/products/{key}?expand=changelog", self.api);
        let Some(changes) = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Changes>(&text).ok())
        else {
            return Vec::new();
        };
        if changes.id.to_string() != key {
            return Vec::new();
        }
        // A pack (an edition sold as the game with more) has no changelog: the game
        // in it has. [Cyberpunk 2077 is two products on GOG, the game 1423049311
        // and the pack 2093619782 that search finds; seen 2026-12-12.]
        if changes.changelog.as_deref().is_none_or(|log| log.trim().is_empty())
            && changes.game_type.as_deref() == Some("pack")
        {
            return match self.games_named(key, "includesGames").and_then(|games| games.first().copied()) {
                Some(game) if game.to_string() != key => {
                    let url = format!("{}/products/{game}?expand=changelog", self.api);
                    match self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Changes>(&text).ok()) {
                        // (Once: a pack inside a pack is not followed further.)
                        Some(inner) if inner.game_type.as_deref() != Some("pack") => self.news(&game.to_string()),
                        _ => Vec::new(),
                    }
                }
                _ => Vec::new(),
            };
        }
        let link = changes.slug.filter(|slug| slug_ok(slug)).map(|slug| store_page(&slug)).unwrap_or_default();
        let mut entries = changelog_entries(changes.changelog.as_deref().unwrap_or_default());
        // Versions with no day of their own: GOG's builds say when each was published.
        if entries.iter().any(|entry| entry.date.is_empty() && !entry.version.is_empty()) {
            let built = self.builds(key);
            for entry in entries.iter_mut().filter(|entry| entry.date.is_empty()) {
                if let Some((_, day)) = built.iter().find(|(version, _)| *version == entry.version) {
                    entry.date = day.clone();
                }
            }
        }
        entries.truncate(8);
        entries
            .into_iter()
            .map(|entry| crate::model::News {
                title: if entry.version.is_empty() { entry.heading } else { String::new() },
                date: entry.date,
                text: entry.text,
                link: link.clone(),
                kind: crate::model::NewsKind::Update,
                version: entry.version,
                ..Default::default()
            })
            .collect()
    }

    /// The game a piece of extra content is for, to be opened from the content's page.
    fn add_on_to(&self, key: &str) -> Option<AppSummary> {
        if !crate::model::valid_key(SourceKind::Gog, key) {
            return None;
        }
        let game = self.game_needed(key)?.to_string();
        let product = self.lookup(&game).ok()?;
        let title = product.title.as_deref().map(str::trim).filter(|title| !title.is_empty())?;
        let mut app = AppSummary::new(AppId::new(SourceKind::Gog, game), title.to_string());
        app.categories = vec!["games"];
        app.homepage = product
            .slug
            .as_deref()
            .filter(|slug| slug_ok(slug))
            .map(store_page)
            .unwrap_or_else(|| "https://www.gog.com/".to_string());
        Some(app)
    }

    /// [Run against api.gog.com for Cyberpunk 2077 (1423049311), which lists
    /// Phantom Liberty among its add-ons; what each is, in one answer for all, on
    /// 2026-12-29.]
    fn add_ons(&self, key: &str) -> Vec<AppSummary> {
        #[derive(Deserialize)]
        struct WithAddOns {
            #[serde(default)]
            title: Option<String>,
            // (Each by itself: an odd one must not lose the rest.)
            #[serde(default, deserialize_with = "super::each")]
            expanded_dlcs: Vec<Product>,
        }
        if !crate::model::valid_key(SourceKind::Gog, key) {
            return Vec::new();
        }
        let asked = self.http.get(&format!("{}/products/{key}?expand=expanded_dlcs", self.api));
        let Some(game) = asked.ok().and_then(|text| serde_json::from_str::<WithAddOns>(&text).ok()) else {
            return Vec::new();
        };
        let mut listed = game.expanded_dlcs;
        listed.retain(|add_on| add_on.title.as_deref().is_some_and(|title| !title.trim().is_empty()));
        listed.truncate(12);
        if listed.is_empty() {
            return Vec::new();
        }
        let keys: Vec<String> = listed.iter().map(|add_on| add_on.id.to_string()).collect();
        // The game's own answer does not say what each is; the rest is kept elsewhere.
        // An add-on that one of these says nothing of is still listed.
        let (said, prices, ratings) = std::thread::scope(|scope| {
            let said = scope.spawn(|| -> Vec<Product> {
                let url = format!("{}/products?ids={}&expand=description", self.api, keys.join(","));
                let answer = self.http.get(&url).unwrap_or_default();
                super::each(&mut serde_json::Deserializer::from_str(&answer)).unwrap_or_default()
            });
            let prices = scope.spawn(|| self.prices_named(&keys.iter().collect::<Vec<_>>()));
            let ratings: Vec<_> = keys.iter().map(|key| scope.spawn(|| self.average_of(key))).collect();
            (
                said.join().unwrap_or_default(),
                prices.join().unwrap_or_default(),
                ratings.into_iter().map(|rating| rating.join().ok().flatten()).collect::<Vec<_>>(),
            )
        });
        let of = game.title.as_deref().map(str::trim).filter(|title| !title.is_empty());
        let of = of.map(|name| AddsTo { id: AppId::new(SourceKind::Gog, key), name: name.to_string() });
        let today = crate::model::date_from_unix(crate::library::now_unix() as i64);
        listed
            .into_iter()
            .zip(ratings)
            .map(|(add_on, rating)| {
                let id = add_on.id.to_string();
                let title = add_on.title.as_deref().unwrap_or_default().trim().to_string();
                let mut app = AppSummary::new(AppId::new(SourceKind::Gog, id.clone()), title);
                app.categories = vec!["games"];
                app.beside = Some(crate::model::Beside::AddOn);
                app.adds_to.clone_from(&of);
                app.homepage = add_on
                    .slug
                    .as_deref()
                    .filter(|slug| slug_ok(slug))
                    .map(store_page)
                    .unwrap_or_else(|| "https://www.gog.com/".to_string());
                let images = add_on.images.as_ref();
                app.icon_url = images
                    .and_then(|i| i.logo2x.as_deref().and_then(own_picture))
                    .or_else(|| images.and_then(|i| i.icon.as_deref().and_then(own_picture)));
                app.released = add_on.release_date.as_deref().and_then(|day| day.get(..10)).map(str::to_string);
                app.to_come = app.released.as_ref().is_some_and(|day| *day > today);
                app.rating = rating;
                if let Some(said) = said.iter().find(|said| said.id == add_on.id) {
                    app.summary = said.opening(300);
                }
                if let Some((_, price, cut)) = prices.iter().find(|(known, ..)| *known == id) {
                    app.price.clone_from(price);
                    app.discount.clone_from(cut);
                }
                app
            })
            .collect()
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(self.lookup(key)?.about())
    }

    /// GOG's background and box art, as its record of the game names them (`_links`
    /// in `v2/games`, which its page asks for already). [Read for Cyberpunk 2077 on
    /// 2026-12-13.]
    fn page_art(&self, key: &str) -> crate::model::Art {
        let Ok(text) = self.http.get(&format!("{}/v2/games/{key}", self.api)) else { return Default::default() };
        let Ok(record) = serde_json::from_str::<Value>(&text) else { return Default::default() };
        let link = |name: &str| {
            record["_links"][name]["href"].as_str().map(|url| url.to_string()).and_then(|url| own_picture(&url))
        };
        // GOG's `backgroundImage` is the same picture faded to grey, made to lie under
        // the text of its own website: never that one, even where it is the only one.
        crate::model::Art { hero: link("galaxyBackgroundImage"), hero_large: None, poster: link("boxArtImage") }
        // (not shown)
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        let Ok(product) = self.lookup(key) else { return Vec::new() };
        product
            .screenshots
            .unwrap_or_default()
            .into_iter()
            .filter_map(|shot| shot.formatter_template_url)
            // A template: "..._{formatter}.png". This form is 1600 wide, a JPEG.
            .filter(|template| template.contains("_{formatter}."))
            .filter_map(|template| {
                let base = template.split("_{formatter}.").next().unwrap_or("");
                own_picture(&format!("{base}_ggvgl_2x.jpg"))
            })
            .take(crate::screenshots::MAX_PICTURES)
            .collect()
    }

    fn reviews(&self, key: &str) -> Vec<Review> {
        self.reviews_spoken(key, "en")
    }

    fn reviews_in(&self, key: &str, language: &str) -> Vec<Review> {
        crate::ratings::own_language_first(language, |code| self.reviews_spoken(key, code))
    }

    /// Who can play, when it came out and its languages, from the answer its tags come
    /// from. GOG tells nobody how many are playing. [Its languages are not always all
    /// there (Cyberpunk 2077 had English alone on 2026-12-23), so one that is missing is
    /// not said to be.]
    fn standing(&self, key: &str, language: &str) -> crate::standing::Standing {
        use crate::standing::{Standing, Translated};
        #[derive(Deserialize)]
        struct Game {
            #[serde(rename = "_embedded")]
            embedded: Embedded,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Embedded {
            product: Dated,
            #[serde(deserialize_with = "super::each")]
            features: Vec<Feature>,
            #[serde(deserialize_with = "super::each")]
            localizations: Vec<Localization>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default, rename_all = "camelCase")]
        struct Dated {
            global_release_date: Option<String>,
        }
        #[derive(Deserialize)]
        struct Feature {
            id: String,
        }
        #[derive(Deserialize)]
        struct Localization {
            #[serde(rename = "_embedded")]
            embedded: Localized,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Localized {
            language: Coded,
            localization_scope: Scope,
        }
        #[derive(Deserialize)]
        struct Coded {
            code: String,
        }
        #[derive(Deserialize)]
        struct Scope {
            #[serde(rename = "type")]
            kind: String,
        }
        if !crate::model::valid_key(SourceKind::Gog, key) {
            return Standing::default();
        }
        let answer = self.http.get(&format!("{}/v2/games/{key}?locale=en-US", self.api)).ok();
        let Some(game) = answer.and_then(|text| serde_json::from_str::<Game>(&text).ok()) else {
            return Standing::default();
        };
        let game = game.embedded;
        let has = |ids: &[&str]| game.features.iter().any(|feature| ids.contains(&feature.id.as_str()));
        let codes: &[&str] = match language {
            "es" => &["es", "es_mx"],
            "pt" => &["pt", "br"],
            "ja" => &["jp"],
            "zh" => &["cn", "zh"],
            _ => &[language],
        };
        let theirs =
            game.localizations.iter().map(|one| &one.embedded).filter(|one| codes.contains(&&*one.language.code));
        let language = theirs
            .map(|one| if one.localization_scope.kind == "audio" { Translated::Spoken } else { Translated::Written })
            .max_by_key(|how| *how == Translated::Spoken);
        let together = has(&["coop"]);
        let released: String = game.product.global_release_date.unwrap_or_default().chars().take(10).collect();
        Standing {
            players: crate::steam_titles::Players {
                alone: has(&["single"]),
                others: together || has(&["multi", "galaxy_multiplayer"]),
                together,
                // (GOG does not say who shares a screen.)
                same_screen: false,
            },
            // (Not one that is still to come.)
            released: match crate::model::days_since(&released, crate::library::now_unix()) {
                Some(_) => released,
                None => String::new(),
            },
            language,
            ..Standing::default()
        }
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let product = self.lookup(key)?;
        let slug = product
            .slug
            .clone()
            .filter(|slug| slug_ok(slug))
            .ok_or_else(|| Error::NotFound(format!("GOG has no page for number {key}.")))?;
        let installers = product.downloads.as_ref().map(|d| d.installers.as_slice()).unwrap_or(&[]);
        // One entry per system the game is made for: this device is offered its own.
        let mut systems = product.systems();
        // A game the person owns is also for every system GOG has an installer of it
        // for, whatever GOG says of where it runs: for a game it no longer sells it
        // says "nowhere", and still hands its owners the installers.
        // [Seen on a real account: Stargunner, with installers for all three.]
        let mine = self.owned.read().unwrap().binary_search(&product.id).is_ok();
        if mine {
            for (named, os) in [("windows", Os::Windows), ("mac", Os::MacOs), ("linux", Os::Linux)] {
                if !systems.contains(&os) && installers.iter().any(|i| i.os == named) {
                    systems.push(os);
                }
            }
        }
        // On Linux a game made for Windows only is offered all the same: what is
        // handed over to is its page at GOG, and it is run through Proton.
        let through_proton = self.os == Os::Linux && systems.contains(&Os::Windows) && !systems.contains(&Os::Linux);
        if through_proton {
            systems.push(Os::Linux);
        }
        // Extra content the person owns goes into the game it is for: which game
        // that is, GOG says in the content's other record.
        let add_on = product.game_type.as_deref() == Some("dlc");
        let game = (add_on && mine).then(|| self.game_needed(key)).flatten();
        // A game the person's account owns: its installer itself, fetched with their
        // sign-in, comes before GOG's page. (Where GOG lists an installer for that
        // system; a few games have none to download.)
        let assets = systems
            .into_iter()
            .flat_map(|os| {
                let named = match os {
                    Os::Windows => "windows",
                    Os::MacOs => "mac",
                    Os::Linux if through_proton => "windows",
                    _ => "linux",
                };
                let of_os = || installers.iter().filter(|i| i.os == named);
                let size = of_os().find(|i| i.language == "en").or_else(|| of_os().next()).map_or(0, |i| i.total_size);
                let asset = |name: &str, url: String, format: Format| Asset {
                    name: name.to_string(),
                    size,
                    url,
                    digest: None,
                    info: Some(AssetInfo {
                        format,
                        os: TargetOs::Known(os),
                        arch: TargetArch::Unknown,
                        libc: None,
                        tv: false,
                        debug: false,
                        android: None,
                    }),
                    adds_source: None,
                    classic: false,
                };
                // Extra content is named with the game it is for; with no game known
                // for it there is nothing to put it into, and only its page is offered.
                let name = match (add_on, game) {
                    (false, _) => Some(crate::gog_titles::name_of(product.id, named)),
                    (true, Some(game)) => Some(crate::gog_titles::name_of_add_on(product.id, named, game)),
                    (true, None) => None,
                };
                let installer = name
                    .filter(|_| mine && of_os().next().is_some())
                    .map(|name| asset("GOG installer", name, Format::GogGame));
                installer.into_iter().chain([asset("Get it on GOG", store_page(&slug), Format::StoreApp)])
            })
            .collect();
        Ok(vec![Release {
            version: self.version_here(installers).unwrap_or_else(|| "latest".to_string()),
            published: product.release_date.clone().unwrap_or_default().chars().take(10).collect(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets,
        }])
    }
}

impl Gog {
    /// The version of the installer this device would use, picked as the install picks
    /// it: the one for its own system (Windows' through Proton, where there is none for
    /// Linux), in English first. Each system's has a version of its own, and the others
    /// say nothing of when this one was last changed.
    fn version_here(&self, installers: &[Installer]) -> Option<String> {
        let has = |named: &str| installers.iter().any(|i| i.os == named);
        let named = match self.os {
            Os::MacOs => "mac",
            Os::Linux if has("linux") => "linux",
            _ => "windows",
        };
        let said = |i: &&Installer| i.version.as_deref().is_some_and(|version| !version.trim().is_empty());
        // (A game with no installer for this system still says which version it is.)
        let mine: Vec<&Installer> = installers.iter().filter(|i| i.os == named || !has(named)).filter(said).collect();
        mine.iter().find(|i| i.language == "en").or(mine.first()).and_then(|i| i.version.clone())
    }

    /// The game a piece of extra content needs, by its number: of those GOG names
    /// (a game sold in several editions has several), the first the person owns,
    /// else the first.
    /// [Seen for a real one, 2026-12-05: `_links.requiresGames` holds one address,
    /// `https://api.gog.com/v2/games/1854689188?locale=en-US`.]
    fn game_needed(&self, key: &str) -> Option<u64> {
        let named = self.games_named(key, "requiresGames")?;
        let owned = self.owned.read().unwrap();
        named.iter().find(|game| owned.binary_search(game).is_ok()).or(named.first()).copied()
    }

    /// The games a product names in one of its lists of other products (`_links` in
    /// `v2/games`): those it needs ("requiresGames"), or those a pack holds
    /// ("includesGames"). By number, at most fifty.
    fn games_named(&self, key: &str, list: &str) -> Option<Vec<u64>> {
        let text = self.http.get(&format!("{}/v2/games/{key}", self.api)).ok()?;
        let record: Value = serde_json::from_str(&text).ok()?;
        let named: Vec<u64> = record
            .get("_links")?
            .get(list)?
            .as_array()?
            .iter()
            .take(50)
            .filter_map(|game| {
                let address = game.get("href")?.as_str()?;
                let number = address.strip_prefix("https://api.gog.com/v2/games/")?.split(['?', '#']).next()?;
                (number.len() <= 20 && number.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| number.parse().ok())
                    .flatten()
            })
            .collect();
        Some(named)
    }

    /// The game's reviews written in one language (one of Crumpet Market's, by its code).
    fn reviews_spoken(&self, key: &str, code: &str) -> Vec<Review> {
        #[derive(Deserialize)]
        struct Page {
            #[serde(rename = "_embedded")]
            embedded: Items,
        }
        #[derive(Deserialize)]
        struct Items {
            #[serde(default)]
            items: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            content: Option<Content>,
            reviewer: Option<Reviewer>,
            date: Option<String>,
            rating: Option<Stars>,
        }
        #[derive(Deserialize)]
        struct Content {
            title: Option<String>,
            description: Option<String>,
        }
        #[derive(Deserialize)]
        struct Reviewer {
            username: Option<String>,
        }
        #[derive(Deserialize)]
        struct Stars {
            value: Option<f32>,
        }
        if !crate::model::valid_key(SourceKind::Gog, key) {
            return Vec::new();
        }
        // As GOG names languages. [Asked of the real service on 2026-12-05: these
        // answered with reviews in that language, or with none.]
        let said = match code {
            "en" => "en-US",   // (not shown)
            "es" => "es-ES",   // (not shown)
            "fr" => "fr-FR",   // (not shown)
            "de" => "de-DE",   // (not shown)
            "pt" => "pt-BR",   // (not shown)
            "it" => "it-IT",   // (not shown)
            "ru" => "ru-RU",   // (not shown)
            "zh" => "zh-Hans", // (not shown)
            "ja" => "ja-JP",   // (not shown)
            "ko" => "ko-KR",   // (not shown)
            _ => return Vec::new(),
        };
        let url = format!("{}/products/{key}/reviews?language=in:{said}&limit=20&order=desc:votes", self.reviews);
        // GOG gives a review no page of its own: they are read on the game's page.
        // (The game is already known from opening its page: no second asking.)
        let page_of_game = self
            .lookup(key)
            .ok()
            .and_then(|product| product.slug)
            .filter(|slug| slug_ok(slug))
            .map(|slug| store_page(&slug))
            .unwrap_or_default();
        let Some(page) = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Page>(&text).ok()) else {
            return Vec::new();
        };
        page.embedded
            .items
            .into_iter()
            .filter_map(|item| {
                let content = item.content?;
                let text = content.description.unwrap_or_default().trim().to_string();
                let stars = item.rating.and_then(|r| r.value).unwrap_or(0.0).round().clamp(0.0, 5.0) as u8;
                (!text.is_empty() && stars >= 1).then(|| Review {
                    stars,
                    title: content.title.unwrap_or_default().trim().to_string(),
                    text,
                    author: item.reviewer.and_then(|r| r.username).unwrap_or_default(),
                    date: item.date.unwrap_or_default().chars().take(10).collect(),
                    version: String::new(),
                    link: page_of_game.clone(),
                    cut: false,
                    language: code.to_string(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game sold only in a pack takes the pack's price: Cyberpunk 2077's game
    /// (1423049311) has none of its own, the pack it is bought as (cyberpunk_2077) has.
    #[test]
    fn a_game_sold_as_a_pack_has_the_packs_price() {
        struct Pages;
        impl crate::http::Http for Pages {
            fn get(&self, url: &str) -> Result<String> {
                if url.contains("/products/prices?ids=1423049311") {
                    return Ok(r#"{"_embedded":{"items":[]},"reason":"PRICES_NOT_FOUND"}"#.to_string());
                }
                if url.contains("/products/1423049311?") {
                    return Ok(r#"{"id":1423049311,"title":"Cyberpunk 2077","slug":"cyberpunk_2077_game","game_type":"game","links":{"purchase_link":"https://www.gog.com/en/checkout/manual/cyberpunk_2077"}}"#.to_string());
                }
                if url.ends_with("/products/2093619782/averageRating") {
                    return Ok(r#"{"value":3.8,"count":20131}"#.to_string());
                }
                if url.ends_with("/products?ids=1423049311,5") {
                    return Ok(r#"[{"id":1423049311,"title":"Cyberpunk 2077","images":{"logo2x":"//images-4.gog-statics.com/ab12_glx_logo_2x.jpg"}}]"#.to_string());
                }
                if url.contains("/catalog?") && url.contains("query=like:Cyberpunk%202077") {
                    return Ok(r#"{"products":[{"id":"1274966284","title":"Cyberpunk 2077: Ultimate Edition","slug":"cyberpunk_2077_ultimate_edition","price":{"final":"$31.99","base":"$79.99","discount":"-60%"}},{"id":"2093619782","title":"Cyberpunk 2077","slug":"cyberpunk_2077","price":{"final":"$17.99","base":"$59.99","discount":"-70%"}}]}"#.to_string());
                }
                Err(crate::Error::NotFound(url.to_string()))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::NotFound(url.into()))
            }
        }
        let gog = Gog::new(Arc::new(Pages), &Platform::preset("linux-x64-arch").unwrap());
        let prices = gog.prices(&["1423049311".to_string()]);
        assert_eq!(prices.len(), 1, "{prices:?}");
        assert_eq!(prices[0].1.as_deref(), Some("$17.99"));
        assert_eq!(prices[0].2.as_ref().map(|d| d.percent), Some(70));

        // Known from the library alone: its rating is the pack's, as on its page, and is
        // noted; its picture is the one GOG's public listing names. One GOG knows
        // nothing of has neither.
        let keys = ["1423049311".to_string(), "5".to_string()];
        assert_eq!(gog.note_controls(&keys), 1);
        let noted = |key: &str| crate::merge::rating_noted(&AppId::new(SourceKind::Gog, key));
        assert_eq!(noted("1423049311").map(|rating| (rating.stars, rating.count)), Some((3.8, 20_131)));
        assert_eq!(noted("5"), None);
        let logo = "https://images-4.gog-statics.com/ab12_glx_logo_2x.jpg";
        assert_eq!(gog.art(&keys), [("1423049311".to_string(), logo.to_string())]);
    }

    /// [As GOG answered for Cyberpunk 2077 on 2026-12-29, shortened.]
    #[test]
    fn a_games_add_ons_say_what_they_are_when_they_came_out_and_what_they_cost() {
        struct Pages;
        impl crate::http::Http for Pages {
            fn get(&self, url: &str) -> Result<String> {
                let said = [
                    (
                        "/products/1423049311?expand=expanded_dlcs",
                        r#"{"id":1423049311,"title":"Cyberpunk 2077","expanded_dlcs":[
                            {"id":1256837418,"title":"Phantom Liberty","slug":"cyberpunk_2077_phantom_liberty","release_date":"2023-09-26T00:50:00+0200","images":{"logo2x":"//images-2.gog-statics.com/ab12_glx_logo_2x.jpg"}},
                            {"id":7,"title":"Odd","content_system_compatibility":{"windows":null}},
                            {"id":5,"title":"Undated","release_date":null},
                            {"id":6,"title":"Far off","release_date":"2099-01-02T00:00:00+0200"}]}"#,
                    ),
                    (
                        "/products?ids=1256837418,5,6&expand=description",
                        r#"[{"id":5,"content_system_compatibility":{"windows":null}},{"id":1256837418,"description":{"lead":"<p>Freedom always comes at a price, and this one is a spy-thriller expansion.</p>"}}]"#,
                    ),
                    (
                        "/products/prices?ids=1256837418,5,6&",
                        r#"{"_embedded":{"items":[{"_embedded":{"product":{"id":1256837418},"prices":[{"basePrice":"2999 USD","finalPrice":"1799 USD"}]}}]}}"#,
                    ),
                    ("/products/1256837418/averageRating", r#"{"value":4.1,"count":1868}"#),
                ];
                let found = said.iter().find(|(part, _)| url.contains(part));
                found.map(|(_, text)| text.to_string()).ok_or(Error::NotFound(url.to_string()))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::NotFound(url.into()))
            }
        }
        let gog = Gog::new(Arc::new(Pages), &Platform::preset("linux-x64-arch").unwrap());
        let add_ons = gog.add_ons("1423049311");
        let [liberty, undated, far_off] = add_ons.as_slice() else { panic!("{add_ons:?}") };
        assert_eq!(liberty.summary, "Freedom always comes at a price, and this one is a spy-thriller expansion.");
        assert_eq!((liberty.released.as_deref(), liberty.to_come), (Some("2023-09-26"), false));
        // A sale says what it usually costs and how much is off.
        assert_eq!(liberty.price.as_deref(), Some("$17.99"));
        let cut = crate::model::Discount { percent: 40, was: "$29.99".into() };
        assert_eq!(liberty.discount, Some(cut));
        assert_eq!(liberty.rating.map(|rating| rating.count), Some(1868));
        assert_eq!(liberty.adds_to.as_ref().map(|to| to.name.as_str()), Some("Cyberpunk 2077"));
        // One that GOG says little of is still listed.
        assert_eq!((undated.name.as_str(), undated.price.as_deref(), undated.to_come), ("Undated", None, false));
        assert!(far_off.to_come);
    }

    /// GOG's words about itself (rewards for GOG GALAXY, "available on GOG.com!") are
    /// not the game's summary nor its description.
    #[test]
    fn gogs_promotion_is_not_what_a_game_is() {
        let html = r#"<div><img src="x"></div><hr><div><b>Rewards for owning The Witcher 3: Wild Hunt</b><br><span>Launch The Witcher 3: Wild Hunt via <b>GOG GALAXY 2.0</b> and start playing. Your rewards will be waiting for you in the Royal Palace in Vizima.</span></div><hr><p>The Witcher 3: Wild Hunt, the RPG epic with a mature, non-linear story, is available on GOG.com!&nbsp;<br><br>We are part of the CD PROJEKT family, so buying here also gives you the chance to support us directly!</p><p>The Witcher 3: Wild Hunt - Expansion Pass also available! The Expansion Pass secures your access to two epic adventures.</p><p>Become a professional monster slayer and embark on an adventure of epic proportions!</p>"#;
        let lines = Product::lines(html);
        assert_eq!(
            lines,
            [
                "The Witcher 3: Wild Hunt, the RPG epic with a mature, non-linear story.",
                "Become a professional monster slayer and embark on an adventure of epic proportions!"
            ]
        );
    }

    /// A game GOG files under "Controller support" is played with a gamepad. (GOG's
    /// own catalogue answer for Cyberpunk 2077.)
    #[test]
    fn a_game_with_controller_support_is_played_with_a_gamepad() {
        let found: Found = serde_json::from_str(include_str!("../../tests/fixtures/gog_catalog_cp2077.json")).unwrap();
        let game = found.products.iter().find_map(|listed| listed.summary("US")).unwrap();
        assert!(game.controls.gamepad, "{}", game.name);
        // And keeps its saves in GOG's cloud, as it is filed.
        assert!(game.cloud_saves, "{}", game.name);
    }

    /// Cyberpunk 2077, 18 with PEGI and 17 with the ESRB in GOG's own answer.
    #[test]
    fn a_game_has_the_age_its_countrys_board_gives_it() {
        let found: Found = serde_json::from_str(include_str!("../../tests/fixtures/gog_catalog_cp2077.json")).unwrap();
        let game = &found.products[0];
        for (country, age) in [("US", 17), ("FR", 18), ("DE", 18), ("BR", 18), ("JP", 18), ("", 18)] {
            let listed = game.summary(country).unwrap();
            assert_eq!((listed.min_age, listed.adult), (Some(age), false), "{country}");
        }
        let said = |name: &str, age: Value| AgeRating { name: name.to_string(), age_rating: age };
        // Not rated by the country's own board: the strictest of the others.
        let others = [said("pegiRating", 12.into()), said("uskRating", "16".into()), said("esrbRating", Value::Null)];
        assert_eq!(age_of(&others, "US"), (Some(16), false));
        assert_eq!(age_of(&others, "GB"), (Some(12), false));
        assert_eq!(age_of(&[], "GB"), (None, false));
        assert_eq!(age_of(&[said("esrbRating", 18.into())], "GB"), (Some(18), true), "adults only");
    }

    /// Each system's installer has a version of its own: Linux' stays behind Windows'.
    #[test]
    fn a_games_version_is_that_of_the_installer_for_this_system() {
        let installer = |os: &str, language: &str, version: &str| Installer {
            os: os.to_string(),
            language: language.to_string(),
            version: (!version.is_empty()).then(|| version.to_string()),
            total_size: 1,
        };
        let all = [
            installer("windows", "de", "1.5"),
            installer("windows", "en", "1.7"),
            installer("mac", "en", ""),
            installer("mac", "fr", "1.6"),
            installer("linux", "en", "1.4"),
        ];
        let on = |preset: &str, installers: &[Installer]| {
            struct Nowhere;
            impl crate::http::Http for Nowhere {
                fn get(&self, url: &str) -> Result<String> {
                    Err(Error::NotFound(url.to_string()))
                }
                fn download(
                    &self,
                    url: &str,
                    _: &std::path::Path,
                    _: &mut dyn FnMut(u64, Option<u64>) -> bool,
                ) -> Result<String> {
                    Err(Error::NotFound(url.into()))
                }
            }
            Gog::new(Arc::new(Nowhere), &Platform::preset(preset).unwrap()).version_here(installers)
        };
        assert_eq!(on("linux-x64-arch", &all).as_deref(), Some("1.4"));
        assert_eq!(on("windows-x64", &all).as_deref(), Some("1.7"));
        assert_eq!(on("macos-arm64", &all).as_deref(), Some("1.6"));
        // Made for Windows only: through Proton, Windows' own.
        assert_eq!(on("linux-x64-arch", &all[..2]).as_deref(), Some("1.7"));
        assert_eq!(on("linux-x64-arch", &all[3..4]).as_deref(), Some("1.6"), "none that could be used here");
        assert_eq!(on("linux-x64-arch", &[]), None);
    }

    /// A game's picture is its wide key art, at the size a tile needs.
    #[test]
    fn a_games_picture_is_its_wide_key_art() {
        let found: Found = serde_json::from_str(include_str!("../../tests/fixtures/gog_catalog_cp2077.json")).unwrap();
        let game = found.products.iter().find_map(|listed| listed.summary("US")).unwrap();
        assert_eq!(
            game.icon_url.as_deref(),
            Some("https://images.gog-statics.com/c75e674590b8947542c809924df30bbef2190341163dd08668e243c266be70c5_product_card_v2_mobile_slider_639.jpg")
        );
        assert_eq!(wide_card("https://images.gog-statics.com/a/../b.png"), None);
    }

    /// Headings and a little of what is under each, as five games' changelogs on GOG
    /// have them (cut short: Cyberpunk 2077's is 260 KB). [Saved 2026-12-12.]
    const CYBERPUNK: &str = "<h4>Patch 2.51 Dec 8th 2026</h4><p><strong>Gameplay</strong></p><ul><li>The Boar Carver knife is now an Iconic weapon with a unique effect.</li><li>Fixed an issue where some cyberware bonuses were not applied correctly.</li></ul><h4>Patch 2.5 Oct 22nd 2026</h4><ul><li>Added new vehicles.</li></ul><h4>Patch 2.01 Oct 5th 2023</h4><ul><li>Fixed a crash.</li></ul><h4>Patch 2.01 Oct 5th 2023</h4><ul><li>Fixed a crash.</li></ul>";
    const STARDEW: &str = "<h4>1.6.3 update (March 27th, 2024)</h4><h5>[New content &amp; features]</h5>\n<ul>\n<li>Added scaling edibility to  juice, jellies, wine, and pickles.</li>\n</ul><h4>Changelog (w/ Spoilers):</h4><ul><li>Void egg is now poisonous.</li></ul><h4>Patch 1.5.1 (December, 24th 2020)</h4><ul><li>Fixed a softlock.</li></ul>";
    const HOLLOW: &str = "<h4>Patch 1.5.75 (28 June 2021)</h4><ul>\n<li>Fixed pantheons getting stuck at end screen when not using a controller</li>\n</ul><hr><h4>Patch 1.3.1.5 Lifeblood (20 April 2018)</h4><ul><li>New boss.</li></ul><h4>Additions</h4><ul><li>New charm.</li></ul><h4>Hollow Knight 1.2.1.0 (The Grimm Troupe) Release Notes</h4><ul><li>Grimm.</li></ul>";
    const WITCHER: &str = "<h4>5.02 PATCH 26.11.2026</h4><ul><li>Stability fixes.</li></ul><h4>5.01 PATCH OCTOBER 8TH, 2026</h4><h4><strong>Gameplay</strong></h4><ul><li>Fixed Roach.</li></ul>";
    const MOONLIGHTER: &str = "<h4>BUGFIX - 2 July 2021</h4><ul><li>Fixed a save issue.</li></ul><h4>Update (25 May 2018)</h4><p>Linux build.</p>";

    #[test]
    fn a_games_changelog_is_read_as_one_note_per_version() {
        let read = |html: &str| -> Vec<(String, String)> {
            changelog_entries(html).into_iter().map(|e| (e.version, e.date)).collect()
        };
        let owned = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs.iter().map(|(v, d)| (v.to_string(), d.to_string())).collect()
        };
        // The same version and day twice is one.
        assert_eq!(read(CYBERPUNK), owned(&[("2.51", "2026-12-08"), ("2.5", "2026-10-22"), ("2.01", "2023-10-05")]));
        // A heading that names neither is part of the note before it.
        assert_eq!(read(STARDEW), owned(&[("1.6.3", "2024-03-27"), ("1.5.1", "2020-12-24")]));
        let stardew = changelog_entries(STARDEW);
        assert!(stardew[0].text.contains("Void egg is now poisonous."), "{}", stardew[0].text);
        assert!(stardew[0].text.contains("Added scaling edibility"), "{}", stardew[0].text);
        // A version without a day is kept, to be dated from GOG's builds.
        assert_eq!(read(HOLLOW), owned(&[("1.5.75", "2021-06-28"), ("1.3.1.5", "2018-04-20"), ("1.2.1.0", "")]));
        // A day written with dots is a day, not a version; capitals are read too.
        assert_eq!(read(WITCHER), owned(&[("5.02", "2026-11-26"), ("5.01", "2026-10-08")]));
        // A day and no version: titled by its own heading.
        let moonlighter = changelog_entries(MOONLIGHTER);
        assert_eq!(read(MOONLIGHTER), owned(&[("", "2021-07-02"), ("", "2018-05-25")]));
        assert_eq!(moonlighter[0].heading, "BUGFIX - 2 July 2021");
        assert_eq!(changelog_entries(""), vec![]);
        assert_eq!(changelog_entries("<p>No headings at all.</p>"), vec![]);
    }

    #[test]
    fn a_changelog_becomes_update_news_linked_to_the_games_page() {
        struct One(String);
        impl Http for One {
            fn get(&self, url: &str) -> Result<String> {
                if url.contains("/products/1423049311?expand=changelog") {
                    Ok(self.0.clone())
                } else if url.contains("/products/2093619782?expand=changelog") {
                    Ok(r#"{"id":2093619782,"slug":"cyberpunk_2077","game_type":"pack","changelog":null}"#.into())
                } else if url.ends_with("/v2/games/2093619782") {
                    Ok(r#"{"_links":{"includesGames":[{"href":"https://api.gog.com/v2/games/1423049311?locale=en-US"}]}}"#.into())
                } else if url.contains("/builds?generation=2") {
                    Ok(r#"{"items":[{"version_name":"1.2.1.0","date_published":"2017-10-26T10:00:00+0000"}]}"#.into())
                } else {
                    Err(Error::NotFound(url.into()))
                }
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::NotFound(url.into()))
            }
        }
        let answer = serde_json::json!({"id": 1423049311u64, "slug": "cyberpunk_2077_game", "changelog": format!("{CYBERPUNK}{HOLLOW}")});
        let gog = Gog::new(Arc::new(One(answer.to_string())), &Platform::preset("linux-x64-arch").unwrap());
        let news = gog.news("1423049311");
        assert!(news.iter().all(|n| n.kind == crate::model::NewsKind::Update));
        assert_eq!(news[0].version, "2.51");
        assert_eq!(news[0].title, "", "titled by the interface, in the person's language");
        assert_eq!(news[0].link, "https://www.gog.com/en/game/cyberpunk_2077_game");
        assert!(news[0].text.contains("Boar Carver"), "{}", news[0].text);
        // A version with no day of its own is dated by GOG's list of builds.
        let dated: Vec<(&str, &str)> = news.iter().map(|n| (n.version.as_str(), n.date.as_str())).collect();
        assert!(dated.contains(&("1.2.1.0", "2017-10-26")), "{dated:?}");
        assert!(news.len() <= 8);
        // The pack search finds has the changelog of the game it holds.
        let packed = gog.news("2093619782");
        assert_eq!(packed.first().map(|n| n.version.as_str()), Some("2.51"));
        // Another number, or not a number: nothing.
        assert!(gog.news("99").is_empty());
        assert!(gog.news("x").is_empty());
    }

    #[test]
    fn a_games_line_and_its_description_leave_out_gogs_small_print() {
        let full = "<img alt=\"\" src=\"https://items.gog.com/x.png\">\n<p style=\"font-size: 0.9em;\">*One-time discount is valid only for pre-orders made before 17 June 2019.</p>\n<br>\n<hr>\n<br>\n<b>Cyberpunk 2077</b> is an open-world, action-adventure story set in Night City.<br><ul><li>* Exclusive Digital Comic is available in English only.</li><li>product_feature_2093619782</li><li>Play as a mercenary outlaw</li></ul>";
        let product = Product {
            description: Some(Description { lead: Some(full.to_string()), full: Some(full.to_string()) }),
            ..serde_json::from_str::<Product>(r#"{"id":1,"title":"Cyberpunk 2077"}"#).unwrap()
        };
        assert_eq!(product.lead(), "Cyberpunk 2077 is an open-world, action-adventure story set in Night City.");
        let about = product.about().unwrap();
        assert!(about.starts_with("Cyberpunk 2077 is an open-world"), "{about}");
        assert!(about.contains("Play as a mercenary outlaw"), "{about}");
        assert!(
            !about.contains("discount") && !about.contains("product_feature") && !about.contains("Digital Comic"),
            "{about}"
        );
    }

    #[test]
    fn on_an_arm_linux_computer_gog_has_nothing_that_runs() {
        let http: Arc<dyn Http> = Arc::new(crate::demo::DemoHttp);
        let x86 = Platform::preset("linux-x64-arch").unwrap();
        let arm = Platform::preset("linux-arm64-debian").unwrap();
        assert!(Gog::new(http.clone(), &x86).available_on(&x86));
        assert!(!Gog::new(http.clone(), &arm).available_on(&arm));
        let mut touch = x86.clone();
        touch.linux.as_mut().unwrap().ubuntu_touch = true;
        assert!(!Gog::new(http, &touch).available_on(&touch));
    }

    #[test]
    fn prices_are_read_in_both_the_ways_gog_writes_them() {
        assert_eq!(price_text("$14.99").as_deref(), Some("$14.99"));
        assert_eq!(price_text("$0.00").as_deref(), Some("Free"));
        assert_eq!(price_text(" "), None);
        assert_eq!(cents_text("1499 USD").as_deref(), Some("$14.99"));
        assert_eq!(cents_text("905 USD").as_deref(), Some("$9.05"));
        assert_eq!(cents_text("0 USD").as_deref(), Some("Free"));
        assert_eq!(cents_text("1499 PLN").as_deref(), Some("14.99 PLN"));
        assert_eq!(cents_text("1699 CAD").as_deref(), Some("$16.99"));
        assert_eq!(cents_text("1399 EUR").as_deref(), Some("€13.99"));
        assert_eq!(cents_text("1499 dollars"), None);
        assert_eq!(cents_text("free"), None);
    }

    /// The picture for the top of a game's page is the clean one, never the one GOG
    /// faded to grey for its own website.
    #[test]
    fn a_pages_artwork_is_the_clean_picture() {
        struct Record;
        impl Http for Record {
            fn get(&self, url: &str) -> Result<String> {
                let clean = match url.ends_with("/v2/games/1") {
                    true => r#""galaxyBackgroundImage":{"href":"https://images.gog-statics.com/clean.jpg"},"#,
                    false => "",
                };
                Ok(format!(
                    r#"{{"_links":{{{clean}"backgroundImage":{{"href":"https://images.gog-statics.com/faded.jpg"}},
                        "boxArtImage":{{"href":"https://images.gog-statics.com/box.jpg"}}}}}}"#
                ))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::NotFound(url.into()))
            }
        }
        let gog = Gog::new(Arc::new(Record), &Platform::preset("linux-x64-arch").unwrap());
        let art = gog.page_art("1");
        assert_eq!(art.hero.as_deref(), Some("https://images.gog-statics.com/clean.jpg"));
        assert_eq!(art.poster.as_deref(), Some("https://images.gog-statics.com/box.jpg"));
        assert_eq!(gog.page_art("2").hero, None, "only the faded one: none");
    }

    #[test]
    fn only_gogs_own_pictures_and_pages_are_used() {
        assert_eq!(
            own_picture("//images-1.gog-statics.com/a.png").as_deref(),
            Some("https://images-1.gog-statics.com/a.png")
        );
        assert!(own_picture("https://images.gog-statics.com/a_b.jpg").is_some());
        assert!(own_picture("https://images.gog-statics.com.example.org/a.jpg").is_none());
        assert!(own_picture("http://images.gog.com/a.jpg").is_none());
        assert!(slug_ok("the_witcher_3_wild_hunt_game") && !slug_ok("../x") && !slug_ok("A") && !slug_ok(""));
    }
}
