//! The Epic Games Store: games for Windows and macOS, one or more of them given away
//! every week.
//!
//! * `POST https://store.epicgames.com/graphql`   search, one game, lists and prices,
//!   and every game whose maker or Epic gives it away
//! * `GET  https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions`
//!   the games Epic itself gives away now, and until when
//!
//! These are the services Epic's own website asks. They need no account, and Epic does
//! not document them: they can change without a word. What is read here was checked
//! against the live services on 2026-12-24. A game is bought and downloaded with the
//! person's Epic account, so the store hands over to the game's page at Epic. Prices are
//! those of the country the device is set to (see `region`).
//!
//! A game goes by its *namespace*, which is what an Epic account's list of games names
//! too: mostly 32 letters and digits, for Epic's oldest games a short word ("fn").

use super::Source;
use crate::account::EpicGame;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::giveaways::Giveaway;
use crate::http::Http;
use crate::library::now_unix;
use crate::model::{AppId, AppSummary, Asset, Discount, Release, SourceKind};
use crate::parental::Rating;
use crate::platform::{Os, Platform};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub struct Epic {
    http: Arc<dyn Http>,
    os: Os,
    /// Whose prices to ask for.
    country: String,
    graphql: String,
    free: String,
    /// The games the person's account owns (see `Catalog::set_epic_owned`).
    owned: Arc<std::sync::RwLock<Vec<EpicGame>>>,
}

/// What is said of an Epic game on Linux: Epic has none made for it.
pub const ON_LINUX: &str = "Made for Windows: Epic has no Linux version of it. It runs on Linux through Proton, which works for most games but not all.";

/// What is said of a game Epic has a page of and does not sell: not yet, or not any more.
const NOT_SOLD: &str = "Epic has a page for it, but does not sell it right now.";

/// What is said where one page is several downloads the account owns. The library knows a
/// game by its page, so that a second one would take the first one's place there.
const SEVERAL: &str = "Epic has more than one download for this game. Crumpet Market offers one of them.";

/// The kind of thing Epic calls a game itself, as opposed to an edition or an add-on.
const GAMES: &str = "games/edition/base";

/// What is asked of every game.
const FIELDS: &str = "namespace title description longDescription effectiveDate releaseDate \
    developerDisplayName publisherDisplayName seller{name} keyImages{type url} tags{id name groupName} \
    categories{path} catalogNs{mappings(pageType:\"productHome\"){pageSlug} ageGatings{ratingSystem ageControl}} productSlug \
    price(country:$country){totalPrice{discountPrice originalPrice currencyCode currencyInfo{decimals}} \
    lineOffers{appliedRules{endDate}}}";

/// The tags Epic puts on what runs on each system.
const WINDOWS: &str = "9547";
const MAC: &str = "10719";

/// How many games are asked for by name in one question.
const AT_ONCE: usize = 20;

/// A game's page at Epic, from the name Epic gives it in addresses.
pub fn store_page(slug: &str) -> String {
    format!("https://store.epicgames.com/en-US/p/{slug}")
}

/// A name as Epic writes them in addresses: letters, digits and hyphens.
pub fn slug_ok(slug: &str) -> bool {
    (1..=160).contains(&slug.len()) && slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// One of Epic's own pictures, by its address. (A trailer is listed among them, under
/// an address no picture has.)
pub fn own_picture(url: &str) -> Option<String> {
    let host = url.strip_prefix("https://")?.split('/').next()?;
    let own = host.ends_with(".epicgames.com") || host.ends_with(".unrealengine.com");
    // (Nothing that could make another host of it than the one read above.)
    let odd = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '@' | '\\');
    (own && !url.chars().any(odd)).then(|| url.to_string())
}

/// The same picture made to fit this size, by Epic's own servers. [Asked of
/// cdn1.epicgames.com on 2026-12-24.]
fn sized(url: &str, wide: u32, high: u32) -> String {
    format!("{url}?h={high}&quality=medium&resize=1&w={wide}")
}

/// A picture from [`sized`] as large as a page shows it; `None` for any other.
pub(crate) fn larger(url: &str) -> Option<String> {
    let (plain, asked) = url.split_once('?')?;
    (asked.ends_with("&w=854") && own_picture(plain).is_some()).then(|| sized(plain, 1280, 720))
}

/// "2026-12-24T16:00:00.000Z" in seconds since 1970.
fn seconds(text: &str) -> Option<u64> {
    let day = crate::indexers::unix_of_date(text)?;
    let mut clock = text.get(11..19)?.split(':').map(|part| part.parse::<i64>().ok());
    let (hour, minute, second) = (clock.next()??, clock.next()??, clock.next()??);
    u64::try_from(day + hour * 3600 + minute * 60 + second).ok()
}

#[derive(Deserialize)]
struct Answer {
    /// Each question's own answer, by the name it was asked under.
    data: Option<Catalog>,
}

#[derive(Deserialize)]
struct Catalog {
    #[serde(rename = "Catalog")]
    catalog: Option<std::collections::HashMap<String, Option<Found>>>,
}

#[derive(Deserialize)]
struct Found {
    #[serde(default, deserialize_with = "super::each")]
    elements: Vec<Offer>,
    #[serde(default)]
    paging: Option<Paging>,
}

#[derive(Deserialize)]
struct Paging {
    #[serde(default)]
    total: usize,
}

/// A game as Epic sells it.
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Offer {
    namespace: String,
    title: String,
    #[serde(default)]
    description: Option<String>,
    /// Markdown.
    #[serde(default)]
    long_description: Option<String>,
    /// From when it can be bought. In 2099 for what cannot: a game with no day yet, and
    /// one no longer sold.
    #[serde(default)]
    effective_date: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    developer_display_name: Option<String>,
    #[serde(default)]
    publisher_display_name: Option<String>,
    #[serde(default)]
    seller: Option<Seller>,
    #[serde(default)]
    key_images: Option<Vec<Image>>,
    #[serde(default)]
    tags: Option<Vec<Tag>>,
    #[serde(default)]
    categories: Option<Vec<Category>>,
    #[serde(default)]
    catalog_ns: Option<Mapped>,
    #[serde(default)]
    product_slug: Option<String>,
    #[serde(default)]
    price: Option<Price>,
    /// Only in the list of what is given away.
    #[serde(default)]
    promotions: Option<Promotions>,
}

#[derive(Deserialize, Clone)]
struct Seller {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize, Clone)]
struct Image {
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Tag {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    /// "genre", "feature", "platform"; and what players answered, or an event.
    #[serde(default)]
    group_name: Option<String>,
}

#[derive(Deserialize, Clone)]
struct Category {
    path: String,
}

#[derive(Deserialize, Clone)]
struct Mapped {
    #[serde(default)]
    mappings: Option<Vec<Mapping>>,
    /// Read loosely: an odd one is no reason to lose the game.
    #[serde(default, rename = "ageGatings")]
    ratings: Value,
}

/// What each ratings board says of a game: its name, and the age from which it may be
/// played. -1 where the board refused to rate it, and nothing where it was not asked.
fn ratings(said: &Value) -> Vec<Rating> {
    let one = |said: &Value| {
        let age = &said["ageControl"];
        let age = age.as_f64().or_else(|| age.as_str()?.trim().parse().ok())?.clamp(-1.0, 99.0) as i32;
        Some(Rating { board: said["ratingSystem"].as_str()?.to_string(), age })
    };
    said.as_array().into_iter().flatten().filter_map(one).collect()
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Mapping {
    #[serde(default)]
    page_slug: Option<String>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Price {
    total_price: Total,
    #[serde(default)]
    line_offers: Option<Vec<Line>>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Total {
    /// Both in the smallest coin of the money they are in.
    discount_price: u64,
    original_price: u64,
    currency_code: String,
    #[serde(default)]
    currency_info: Option<Currency>,
}

#[derive(Deserialize, Clone)]
struct Currency {
    /// 2 for dollars, 0 for yen.
    #[serde(default)]
    decimals: Option<u32>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(default)]
    applied_rules: Option<Vec<Rule>>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Rule {
    #[serde(default)]
    end_date: Option<String>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Promotions {
    #[serde(default)]
    promotional_offers: Option<Vec<Promotion>>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Promotion {
    #[serde(default)]
    promotional_offers: Option<Vec<Given>>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Given {
    start_date: Option<String>,
    end_date: Option<String>,
    discount_setting: Setting,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Setting {
    /// What is left to pay, out of a hundred: 0 is a gift.
    discount_percentage: u32,
}

/// A game given away right now.
#[derive(Clone)]
struct Gift {
    slug: String,
    title: String,
    /// When it stops, in seconds since 1970.
    until: u64,
}

impl Total {
    /// An amount as `region::money` takes it, in hundredths.
    fn hundredths(&self, amount: u64) -> u64 {
        match self.currency_info.as_ref().and_then(|info| info.decimals).unwrap_or(2) {
            2 => amount,
            fewer @ 0..=1 => amount.saturating_mul(10u64.pow(2 - fewer)),
            more => amount / 10u64.pow((more - 2).min(9)),
        }
    }

    /// An amount as it is shown.
    fn said(&self, amount: u64) -> String {
        crate::region::money(self.hundredths(amount), &self.currency_code)
    }
}

impl Price {
    fn cut(&self) -> Option<Discount> {
        let total = &self.total_price;
        Discount::between(total.original_price, total.discount_price, 0, total.said(total.original_price))
    }

    /// Is all of a price taken off? (A game that never cost anything has none to take off.)
    fn nothing_left(&self) -> bool {
        self.total_price.discount_price == 0 && self.total_price.original_price > 0
    }

    /// When the lower price ends: of more than one cut, the first to end changes it.
    fn ends(&self) -> Option<u64> {
        let rules = self.line_offers.iter().flatten().flat_map(|line| line.applied_rules.iter().flatten());
        rules.filter_map(|rule| seconds(rule.end_date.as_deref()?)).min()
    }
}

impl Offer {
    fn slug(&self) -> Option<String> {
        let mapped = self.catalog_ns.iter().filter_map(|ns| ns.mappings.as_ref()).flatten();
        mapped
            .filter_map(|mapping| mapping.page_slug.as_deref())
            .chain(self.product_slug.as_deref())
            // (Older games' names end in "/home".)
            .map(|slug| slug.trim_end_matches("/home"))
            .find(|slug| slug_ok(slug))
            .map(str::to_string)
    }

    fn key(&self) -> Option<String> {
        crate::model::valid_key(SourceKind::Epic, &self.namespace).then(|| self.namespace.clone())
    }

    fn tagged(&self, id: &str) -> bool {
        self.tags.iter().flatten().any(|tag| tag.id.as_deref() == Some(id))
    }

    fn named(&self, group: &str) -> impl Iterator<Item = &str> {
        let group = group.to_string();
        self.tags
            .iter()
            .flatten()
            .filter(move |tag| tag.group_name.as_deref() == Some(&group))
            .filter_map(|tag| tag.name.as_deref())
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }

    /// The systems it is made for. One that names none is for Windows, as nearly all are.
    fn systems(&self) -> Vec<Os> {
        let mac = self.tagged(MAC) || self.tagged("9548");
        let windows = self.tagged(WINDOWS) || !mac;
        [(windows, Os::Windows), (mac, Os::MacOs)].into_iter().filter_map(|(on, os)| on.then_some(os)).collect()
    }

    /// Can it be bought today? What cannot has a price all the same, made up to fill the
    /// place (The Witcher 4 at $199.99), which is not to be shown. One in a sale is sold,
    /// whatever its day says. [Palworld: a day in 2099, and 30% off, on 2026-12-24.]
    fn sold(&self, now: u64) -> bool {
        self.effective_date.as_deref().and_then(seconds).is_none_or(|day| day <= now)
            || self.price.as_ref().is_some_and(|price| price.cut().is_some())
    }

    /// The first of these kinds of picture it has.
    fn picture(&self, kinds: &[&str]) -> Option<String> {
        let images = self.key_images.as_deref().unwrap_or_default();
        kinds.iter().find_map(|kind| images.iter().filter(|i| i.kind == *kind).find_map(|i| own_picture(&i.url)))
    }

    /// Its long description without the notes Epic's own page is laid out by
    /// ("<!--textBlock-->").
    fn text(&self) -> Option<String> {
        let mut rest = self.long_description.as_deref().unwrap_or_default();
        let mut text = String::new();
        while let Some((before, after)) = rest.split_once("<!--") {
            text.push_str(before);
            rest = after.split_once("-->").map_or("", |(_, after)| after);
        }
        text.push_str(rest);
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
    }

    /// The game in a line. A few are described by their own name alone (Fortnite is):
    /// for those, the first line of the long description that is a sentence.
    fn line(&self) -> String {
        let said = self.description.as_deref().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        if !said.is_empty() && said != self.title.trim() {
            return said;
        }
        let text = self.text().unwrap_or_default();
        let sentence = text
            .lines()
            .map(str::trim)
            .find(|line| line.chars().count() >= 30 && !line.starts_with(['#', '!', '[', '<', '*', '-', '|']));
        sentence.map(str::to_string).unwrap_or(said)
    }

    fn summary(&self, now: u64, gifts: &[Gift], country: &str) -> Option<AppSummary> {
        let title = self.title.trim();
        let slug = self.slug();
        if title.is_empty() {
            return None;
        }
        let mut app = AppSummary::new(AppId::new(SourceKind::Epic, self.key()?), title.to_string());
        app.summary = self.line();
        let seller = self.seller.as_ref().and_then(|seller| seller.name.as_ref());
        app.author = [self.developer_display_name.as_ref(), self.publisher_display_name.as_ref(), seller]
            .into_iter()
            .flatten()
            .map(|name| name.trim())
            .find(|name| !name.is_empty())
            .unwrap_or_default()
            .to_string();
        app.homepage = slug.as_deref().map_or_else(|| "https://store.epicgames.com/".to_string(), store_page);
        app.categories = vec!["games"];
        app.game_kind = self.named("genre").find_map(crate::categories::map::game_kind);
        app.controls.gamepad = self.tagged("9549");
        app.cloud_saves = self.tagged("21894");
        let ratings = self.catalog_ns.as_ref().map(|ns| ratings(&ns.ratings)).unwrap_or_default();
        (app.min_age, app.adult) = crate::parental::age_in(&ratings, country);
        app.icon_url = self
            .picture(&["OfferImageWide", "DieselStoreFrontWide", "featuredMedia", "OfferImageTall", "Thumbnail"])
            .map(|url| sized(&url, 854, 480));
        if gifts.iter().any(|gift| Some(&gift.slug) == slug.as_ref()) {
            app.price = Some("Free".to_string()); // (not shown)
            app.discount = self.price.as_ref().and_then(|price| {
                let usual = price.total_price.original_price;
                Discount::between(usual, 0, 100, price.total_price.said(usual))
            });
        } else if self.sold(now) {
            app.price = self.price.as_ref().map(|price| price.total_price.said(price.total_price.discount_price));
            app.discount = self.price.as_ref().and_then(Price::cut);
        }
        Some(app)
    }
}

/// What to ask of Epic's catalogue: the parts left out are not asked.
#[derive(Default)]
struct Asked<'a> {
    keywords: Option<&'a str>,
    tag: Option<&'a str>,
    discounted: bool,
    /// Only what costs nothing now: with `discounted`, what is given away.
    for_nothing: bool,
    /// Only what is out, and sold.
    out: bool,
    count: usize,
    start: usize,
    order: &'a str,
}

/// Epic's genres for a kind of game, by its number for each. One, since Epic can be
/// asked for one only. [Read from its games' own tags on 2026-12-24, and from its list of tags on 2026-12-28.]
fn genre_of_kind(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "action" => "1216",
        "adventure" => "1117",
        "arcade" => "1151",
        "puzzle" => "1298",
        "board" => "1181",
        "rpg" => "1367",
        "shooter" => "1210",
        "strategy" => "1115",
        "simulation" => "1393",
        "racing" => "1212",
        "sports" => "1283",
        "fighting" => "1344",
        "horror" => "1218",
        "survival" => "1080",
        "casual" => "1296",
        _ => return None,
    })
}

const NEW: &str = "releaseDate";
const TELLING: &str = "relevancy";

/// Epic's lists for the end of the home page. It has no list of what sells best that can
/// be asked for, so these are what is new and what is discounted. [Its "top-sellers"
/// answered with a title and no games on 2026-12-24.]
const SHELVES: [crate::shelves::Shelf; 9] = {
    use crate::shelves::Shelf;
    const fn shelf(key: &'static str, title: &'static str) -> Shelf {
        Shelf { key, title, per: 40, first: 1 }
    }
    [
        shelf("sale", "Discounted on Epic"),
        shelf("new", "New on Epic"),
        shelf("rpg", "New role-playing games on Epic"),
        shelf("strategy", "New strategy games on Epic"),
        shelf("action", "New action games on Epic"),
        shelf("adventure", "New adventure games on Epic"),
        shelf("simulation", "New simulation games on Epic"),
        shelf("shooter", "New shooters on Epic"),
        shelf("racing", "New racing games on Epic"),
    ]
};

impl Epic {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Epic {
        Epic::with_apis(
            http,
            platform,
            "https://store.epicgames.com/graphql",
            "https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions",
        )
    }

    pub fn with_apis(http: Arc<dyn Http>, platform: &Platform, graphql: &str, free: &str) -> Epic {
        Epic {
            http,
            os: platform.os,
            country: "US".to_string(),
            graphql: graphql.to_string(),
            free: free.to_string(),
            owned: Default::default(),
        }
    }

    /// Share the catalog's list of the games the person's account owns.
    pub fn owned_by(mut self, owned: Arc<std::sync::RwLock<Vec<EpicGame>>>) -> Self {
        self.owned = owned;
        self
    }

    /// What the account owns under this key: mostly one game.
    fn mine(&self, key: &str) -> Vec<EpicGame> {
        self.owned.read().unwrap().iter().filter(|game| game.namespace == key).cloned().collect()
    }

    /// Of those, what can be downloaded for this system, the game itself first where a page
    /// is several downloads.
    fn to_download(&self, key: &str, title: &str) -> Vec<EpicGame> {
        let mut mine = self.mine(key);
        mine.retain(|game| {
            game.through.is_empty() && if self.os == Os::MacOs { game.mac.is_some() } else { game.windows.is_some() }
        });
        // (The account's list and the shop do not write a name's marks alike: "®", ":".)
        let plain = |name: &str| name.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
        mine.sort_by_key(|game| plain(&game.title) != plain(title));
        mine
    }

    /// A game the account owns and Epic's shop has no page of any more, from what the
    /// account's own list says of it.
    fn no_longer_sold(&self, key: &str) -> Option<Offer> {
        let game = self.mine(key).into_iter().next()?;
        let on = [(game.windows.is_some(), WINDOWS), (game.mac.is_some(), MAC)];
        let tags: Vec<Value> = on.iter().filter(|(on, _)| *on).map(|(_, id)| json!({ "id": id })).collect();
        serde_json::from_value(json!({
            "namespace": game.namespace,
            "title": game.title,
            "effectiveDate": "2099-01-01T00:00:00.000Z",
            "keyImages": [{ "type": "OfferImageWide", "url": game.picture }],
            "tags": tags,
        }))
        .ok()
    }

    /// Ask for the prices of this country (two letters, as in `CA`); anything that is
    /// not a country code leaves it as it was.
    pub fn in_country(mut self, code: &str) -> Self {
        if let Some(country) = crate::region::country(code) {
            self.country = country;
        }
        self
    }

    /// Would it run here? A Windows game does on Linux too, through Proton. Where
    /// nothing of Epic's runs (a phone) the pages are only read, and say so elsewhere.
    fn made_for_here(&self, offer: &Offer) -> bool {
        match self.os {
            Os::Linux => offer.systems().contains(&Os::Windows),
            Os::Windows | Os::MacOs => offer.systems().contains(&self.os),
            _ => true,
        }
    }

    /// Send a question and read each part of the answer. Epic says what is wrong with a
    /// question in an answer of its own, with nothing found: that is a failure, not
    /// "no such game".
    fn ask(&self, body: &Value) -> Result<std::collections::HashMap<String, Option<Found>>> {
        let answer: Answer = serde_json::from_str(&self.http.post_json(&self.graphql, &body.to_string())?)?;
        answer
            .data
            .and_then(|data| data.catalog)
            .ok_or_else(|| Error::Parse("Epic's store did not answer the question".to_string()))
    }

    /// Games that answer to this, in its order, and how many there are in all.
    fn list(&self, asked: &Asked) -> Result<(Vec<Offer>, usize)> {
        // (The day, not the moment: an answer is kept by its question, and a question
        // that is never the same twice would be asked every time.)
        let today = crate::model::date_from_unix(now_unix() as i64);
        let until = asked.out.then(|| format!("[,{today}T00:00:00.000Z]"));
        let query = format!(
            "query($country:String!,$keywords:String,$count:Int,$start:Int,$order:String,$tag:String,$until:String,$sale:Boolean,$nothing:Boolean){{\
             Catalog{{searchStore(country:$country,locale:\"en-US\",category:\"{GAMES}\",keywords:$keywords,count:$count,\
             start:$start,sortBy:$order,sortDir:\"DESC\",tag:$tag,releaseDate:$until,effectiveDate:$until,onSale:$sale,freeGame:$nothing){{\
             paging{{total}} elements{{{FIELDS}}}}}}}}}"
        );
        let mut variables = json!({
            "country": self.country,
            "count": asked.count.clamp(1, 40),
            "start": asked.start,
            "order": asked.order,
        });
        // What is not asked is left out: Epic takes `null` for an answer to look for.
        let parts = [
            ("keywords", asked.keywords.map(Value::from)),
            ("tag", asked.tag.map(Value::from)),
            ("until", until.map(Value::from)),
            ("sale", asked.discounted.then_some(Value::from(true))),
            ("nothing", asked.for_nothing.then_some(Value::from(true))),
        ];
        for (name, value) in parts {
            if let Some(value) = value {
                variables[name] = value;
            }
        }
        let mut found = self.ask(&json!({ "query": query, "variables": variables }))?;
        let found = found.remove("searchStore").flatten();
        let found = found.ok_or_else(|| Error::Parse("Epic's store did not answer the question".to_string()))?;
        let total = found.paging.map_or(0, |paging| paging.total);
        Ok((found.elements, total))
    }

    /// These games, by their keys, in one question for every twenty. One Epic does not
    /// know is left out.
    fn many(&self, keys: &[String]) -> Result<Vec<Offer>> {
        let known: Vec<&String> = keys.iter().filter(|key| crate::model::valid_key(SourceKind::Epic, key)).collect();
        let mut offers = Vec::new();
        for some in known.chunks(AT_ONCE) {
            // (A key is letters, digits and hyphens: `valid_key`.)
            let parts: String = some
                .iter()
                .enumerate()
                .map(|(at, key)| {
                    format!(
                        "g{at}:searchStore(country:$country,locale:\"en-US\",category:\"{GAMES}\",namespace:\"{key}\",count:5)\
                         {{elements{{{FIELDS}}}}} "
                    )
                })
                .collect();
            let query = format!("query($country:String!){{Catalog{{{parts}}}}}");
            let mut found = self.ask(&json!({ "query": query, "variables": { "country": self.country } }))?;
            for (at, key) in some.iter().enumerate() {
                let elements = found.remove(&format!("g{at}")).flatten().map(|f| f.elements).unwrap_or_default();
                // More than one where a game is also sold in another printing: the one
                // that is sold, before one that is not.
                let mut own: Vec<Offer> =
                    elements.into_iter().filter(|o| o.namespace == **key && o.slug().is_some()).collect();
                own.sort_by_key(|offer| !offer.sold(now_unix()));
                offers.extend(own.into_iter().next());
            }
        }
        Ok(offers)
    }

    fn lookup(&self, key: &str) -> Result<Offer> {
        self.many(&[key.to_string()])?
            .into_iter()
            .next()
            .or_else(|| self.no_longer_sold(key))
            .ok_or_else(|| Error::NotFound(format!("Epic has no game under \"{key}\".")))
    }

    /// The games Epic gives away right now. None where it does not answer.
    fn gifts(&self) -> Vec<Gift> {
        self.gifts_said().unwrap_or_default()
    }

    /// The same, telling no gifts from no answer.
    /// [On 2026-12-24 a gift had an offer of its own, in a namespace all of that season's
    /// gifts share, and only its page's name led to the game.]
    fn gifts_said(&self) -> Option<Vec<Gift>> {
        let url = format!("{}?locale=en-US&country={}&allowCountries={}", self.free, self.country, self.country);
        let answer: Answer = serde_json::from_str(&self.http.get(&url).ok()?).ok()?;
        let found = answer.data?.catalog?.remove("searchStore").flatten()?;
        let now = now_unix();
        let given_until = |offer: &Offer| {
            let all = offer.promotions.as_ref()?.promotional_offers.iter().flatten();
            all.flat_map(|promotion| promotion.promotional_offers.iter().flatten())
                .filter(|given| given.discount_setting.discount_percentage == 0)
                .filter_map(|given| {
                    Some((seconds(given.start_date.as_deref()?)?, seconds(given.end_date.as_deref()?)?))
                })
                .find(|(from, until)| (*from..*until).contains(&now))
                .map(|(_, until)| until)
        };
        // (An add-on's page can be its game's, which is not given away with it. [What Epic
        // files them under is as its own catalogue had it; none was given away to see.])
        let part = |offer: &Offer| {
            let mut filed = offer.categories.iter().flatten().map(|filed| filed.path.as_str());
            filed.any(|path| path.starts_with("addons") || path.starts_with("digitalextras"))
        };
        let gifts = found.elements.into_iter().filter(|offer| !part(offer)).filter_map(|offer| {
            Some(Gift { until: given_until(&offer)?, slug: offer.slug()?, title: offer.title.trim().to_string() })
        });
        Some(gifts.collect())
    }

    /// Offers as they are shown, without what would not run here.
    fn shown(&self, offers: &[Offer]) -> Vec<AppSummary> {
        let here: Vec<&Offer> =
            offers.iter().filter(|offer| offer.slug().is_some() && self.made_for_here(offer)).collect();
        if here.is_empty() {
            return Vec::new();
        }
        let (now, gifts) = (now_unix(), self.gifts());
        let mut seen = std::collections::HashSet::new();
        here.into_iter()
            .filter_map(|offer| offer.summary(now, &gifts, &self.country))
            .filter(|app| seen.insert(app.id.clone()))
            .collect()
    }
}

impl Source for Epic {
    fn kind(&self) -> SourceKind {
        SourceKind::Epic
    }

    /// Epic sells for Windows and macOS. Its Windows games run on Linux through Proton,
    /// on an x86 processor only.
    fn available_on(&self, platform: &Platform) -> bool {
        match platform.os {
            Os::Windows | Os::MacOs => true,
            Os::Linux => platform.arch == crate::platform::Arch::X86_64,
            _ => false,
        }
    }

    fn readable_on(&self, _: &Platform) -> bool {
        true
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let words = query.trim();
        if words.chars().count() < 2 {
            return Ok(Vec::new());
        }
        let asked = Asked { keywords: Some(words), count: limit, order: TELLING, ..Asked::default() };
        let mut apps = self.shown(&self.list(&asked)?.0);
        apps.truncate(limit.max(1));
        Ok(apps)
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some("Epic Games")
    }

    /// Its genres, then what it offers ("Co-op", "Cloud Saves"), as Epic names them.
    /// Not what else Epic keeps there: systems, sales, players' answers.
    fn tags(&self, key: &str) -> Vec<String> {
        let Ok(offer) = self.lookup(key) else { return Vec::new() };
        offer.named("genre").chain(offer.named("feature")).map(str::to_string).collect()
    }

    fn lists_kind(&self, key: &str) -> bool {
        key == "games"
    }

    /// Epic's newest games that run here, of a kind of game or of every kind.
    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        if key != "games" {
            return None;
        }
        let tag = match game {
            None => None,
            Some(kind) => Some(genre_of_kind(kind)?),
        };
        let asked = Asked { tag, out: true, count: limit * 2, order: NEW, ..Asked::default() };
        let mut apps = self.shown(&self.list(&asked).ok()?.0);
        apps.truncate(limit);
        for app in &mut apps {
            app.game_kind = app
                .game_kind
                .or_else(|| crate::categories::GAME_KINDS.iter().map(|k| k.key).find(|k| Some(*k) == game));
        }
        (!apps.is_empty()).then(|| super::Browsed { order: "New on Epic".to_string(), apps })
    }

    /// What Epic gives away itself, first; then what makers give away there, the dearest
    /// first. [All of them were in one answer of the catalogue on 2026-12-29, Epic's own too.
    /// On 2026-12-24 that one had been at its full price there, so it is looked up where the
    /// answer lacks it.]
    fn giveaways(&self, limit: usize) -> Vec<Giveaway> {
        let gifts = self.gifts();
        let asked = Asked { discounted: true, for_nothing: true, count: 40, order: TELLING, ..Asked::default() };
        let mut offers = self.list(&asked).map(|(offers, _)| offers).unwrap_or_default();
        offers.retain(|offer| offer.price.as_ref().is_some_and(Price::nothing_left));
        let gift_of = |offer: &Offer| gifts.iter().find(|gift| Some(&gift.slug) == offer.slug().as_ref());
        for gift in &gifts {
            if offers.iter().any(|offer| offer.slug().as_ref() == Some(&gift.slug)) {
                continue;
            }
            // The game itself, found by its title and known by its page (see `gifts_said`).
            let asked = Asked { keywords: Some(&gift.title), count: 10, order: TELLING, ..Asked::default() };
            let found = self.list(&asked).map(|(offers, _)| offers).unwrap_or_default();
            offers.extend(found.into_iter().find(|offer| offer.slug().as_ref() == Some(&gift.slug)));
        }
        offers.retain(|offer| {
            offer.slug().is_some() && self.made_for_here(offer) && self.mine(&offer.namespace).is_empty()
        });
        let usual = |offer: &Offer| offer.price.as_ref().map_or(0, |price| price.total_price.original_price);
        offers.sort_by_key(|offer| (gift_of(offer).is_none(), std::cmp::Reverse(usual(offer))));
        let now = now_unix();
        let mut seen = std::collections::HashSet::new();
        offers
            .iter()
            .filter_map(|offer| {
                let until = match gift_of(offer) {
                    Some(gift) => Some(gift.until),
                    None => offer.price.as_ref().and_then(Price::ends),
                };
                Some(Giveaway { app: offer.summary(now, &gifts, &self.country)?, until })
            })
            // (A game that never costs anything can be what a gift's page leads to.)
            .filter(|given| given.app.discount.is_some() && seen.insert(given.app.id.clone()))
            .take(limit)
            .collect()
    }

    fn shelves(&self) -> Vec<crate::shelves::Shelf> {
        SHELVES.to_vec()
    }

    fn shelf(&self, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
        let Some(shelf) = SHELVES.iter().find(|shelf| shelf.key == key) else { return Ok(None) };
        let start = page.saturating_sub(1) * shelf.per;
        let asked = Asked {
            tag: genre_of_kind(key),
            discounted: key == "sale",
            out: key != "sale",
            count: shelf.per,
            start,
            order: if key == "sale" { TELLING } else { NEW },
            ..Asked::default()
        };
        let (offers, total) = self.list(&asked)?;
        if offers.is_empty() {
            return Ok(None);
        }
        Ok(Some((self.shown(&offers), start + shelf.per >= total)))
    }

    /// Epic's newest games of the same genre.
    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        let Ok(offer) = self.lookup(key) else { return Vec::new() };
        let mut genres = offer.tags.iter().flatten().filter(|tag| tag.group_name.as_deref() == Some("genre"));
        let Some(tag) = genres.find_map(|tag| tag.id.as_deref()) else { return Vec::new() };
        let asked = Asked { tag: Some(tag), out: true, count: limit * 2, order: NEW, ..Asked::default() };
        let mut apps = self.list(&asked).map(|(offers, _)| self.shown(&offers)).unwrap_or_default();
        apps.retain(|app| app.id.key != key);
        apps.truncate(limit);
        apps
    }

    fn prices(&self, keys: &[String]) -> Vec<(String, Option<String>, Option<Discount>)> {
        // (What was not answered is left out: a gift taken for a game at its full price
        // would be told of as new on sale the next time.)
        let Some(gifts) = self.gifts_said() else { return Vec::new() };
        let now = now_unix();
        keys.chunks(AT_ONCE)
            .flat_map(|some| self.many(some).unwrap_or_default())
            .filter_map(|offer| offer.summary(now, &gifts, &self.country))
            .map(|app| (app.id.key, app.price, app.discount))
            .collect()
    }

    fn names(&self, keys: &[String]) -> Vec<(String, String)> {
        let offers = self.many(keys).unwrap_or_default();
        offers.into_iter().map(|offer| (offer.namespace, offer.title.trim().to_string())).collect()
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let offer = self.lookup(key)?;
        let (now, gifts) = (now_unix(), self.gifts());
        let mut app = offer
            .summary(now, &gifts, &self.country)
            .ok_or_else(|| Error::NotFound(format!("Epic has no game under \"{key}\".")))?;
        app.warning = if !offer.sold(now) && app.price.is_none() {
            Some(NOT_SOLD.to_string())
        } else if self.to_download(key, &offer.title).len() > 1 {
            Some(SEVERAL.to_string())
        } else {
            (self.os == Os::Linux).then(|| ON_LINUX.to_string())
        };
        Ok(app)
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        let offer = self.lookup(key)?;
        Ok(offer.text().or_else(|| offer.description.filter(|text| !text.trim().is_empty())))
    }

    fn page_art(&self, key: &str) -> crate::model::Art {
        let Ok(offer) = self.lookup(key) else { return Default::default() };
        let hero = offer.picture(&["OfferImageWide", "DieselStoreFrontWide"]);
        crate::model::Art {
            hero_large: hero.clone(),
            hero: hero.map(|url| sized(&url, 1920, 1080)),
            poster: offer
                .picture(&["OfferImageTall", "DieselStoreFrontTall", "Thumbnail"])
                .map(|url| sized(&url, 600, 800)),
        }
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        let Ok(offer) = self.lookup(key) else { return Vec::new() };
        let shots = offer.key_images.iter().flatten().filter(|image| image.kind == "featuredMedia");
        shots
            .filter_map(|image| own_picture(&image.url))
            .map(|url| sized(&url, 1600, 900))
            .take(crate::screenshots::MAX_PICTURES)
            .collect()
    }

    /// Who can play, when it came out, when its lower price ends, and whether it sells
    /// things inside. [Epic says its languages in words on its page alone.]
    fn standing(&self, key: &str, _language: &str) -> crate::standing::Standing {
        use crate::standing::{Inside, Standing};
        let Ok(offer) = self.lookup(key) else { return Standing::default() };
        let (together, same_screen) = (offer.tagged("1264"), offer.tagged("1183"));
        let released: String = offer.release_date.as_deref().unwrap_or_default().chars().take(10).collect();
        let slug = offer.slug();
        let gift = self.gifts().into_iter().find(|gift| Some(&gift.slug) == slug.as_ref());
        Standing {
            players: crate::steam_titles::Players {
                alone: offer.tagged("1370"),
                others: together || same_screen || offer.tagged("1203") || offer.tagged("29088"),
                together,
                same_screen,
            },
            released: match crate::model::days_since(&released, now_unix()) {
                Some(_) => released,
                None => String::new(),
            },
            sale_ends: gift
                .map(|gift| gift.until)
                .or_else(|| offer.price.as_ref().filter(|p| p.cut().is_some())?.ends()),
            inside: Inside {
                purchases: offer
                    .categories
                    .iter()
                    .flatten()
                    .any(|category| category.path.starts_with("attention/in-app-purchases")),
                ..Inside::default()
            },
            ..Standing::default()
        }
    }

    /// Epic says no version and publishes no list of them: one entry, its page, for each
    /// system the game runs on.
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let offer = self.lookup(key)?;
        let page = offer.slug().map(|slug| store_page(&slug));
        let mine = self.to_download(key, &offer.title);
        if page.is_none() && mine.is_empty() {
            return Err(Error::NotFound(format!("Epic has no page for \"{key}\".")));
        }
        let mut systems = offer.systems();
        if self.os == Os::Linux && systems.contains(&Os::Windows) {
            systems.push(Os::Linux);
        }
        let asset = |name: String, url: String, format: Format, os: Os| Asset {
            name,
            size: 0,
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
        // A game the person owns can be downloaded with their sign-in: that, before
        // Epic's page. Only for this system: Epic gives no file to save for another.
        let own = |os: Os| -> Option<Asset> {
            let named = if os == Os::MacOs { "mac" } else { "windows" };
            let game = mine.first().filter(|_| os == self.os)?;
            let url = crate::account::epic_download(&game.app, named);
            Some(asset("Epic download".to_string(), url, Format::EpicGame, os))
        };
        let mut assets = Vec::new();
        for os in systems {
            assets.extend(own(os));
            assets.extend(page.clone().map(|page| asset("Get it on Epic".to_string(), page, Format::StoreApp, os)));
        }
        let version = mine.first().and_then(|game| match self.os {
            Os::MacOs => game.mac.clone(),
            _ => game.windows.clone(),
        });
        let published: String = offer.release_date.as_deref().unwrap_or_default().chars().take(10).collect();
        Ok(vec![Release {
            version: version.filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "latest".to_string()),
            published: crate::model::days_since(&published, now_unix()).map(|_| published).unwrap_or_default(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets,
        }])
    }
}

#[cfg(test)]
mod tests;
