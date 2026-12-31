//! What a game costs across the stores that sell it officially, the lowest it has been,
//! and what the person has seen it cost.
//!
//! * IsThereAnyDeal, with the person's own key: `GET https://api.isthereanydeal.com/games/lookup/v1?key=…&appid={steam}`
//!   for its id, then `POST /games/prices/v3?key=…&country={country}` with `["{id}"]`:
//!   each store's price in the person's country and money, and the lowest ever, in the
//!   last year and in the last three months. It covers authorised sellers only, never
//!   key marketplaces. Its terms allow an app open to the public, ask for a link to it,
//!   and forbid changing what it gives (so its links go as they come, with its tags).
//!   One key serves 1,000 requests in five minutes, shared by everyone using it, so
//!   a key in Crumpet's code would run dry for all: the person brings their own.
//!   It is off until one is given. [Its terms also forbid an app that "could be
//!   considered a competition" to it: not to be offered to people until the maintainer
//!   has asked IsThereAnyDeal whether a store's price panel is one.]
//! * A record of its own ([`note`], [`seen`]): what each of the person's favourites
//!   cost each time its store was asked (as the price watch does), kept on the device.
//!
//! CheapShark, which needs no key, is not used: its terms forbid its API to an app
//! with affiliate links of its own at any store it follows, which Crumpet means to
//! have (see the module above).
//!
//! [IsThereAnyDeal written from its published API description (v2.11.0) and its
//! answer without a key checked; not run with a key.]

use super::{Credit, Ids, Licence, Matched};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub const ITAD: &str = "https://api.isthereanydeal.com";
const ITAD_TERMS: Licence = Licence { name: "IsThereAnyDeal's API terms", link: "https://docs.isthereanydeal.com/" };

/// An amount of money, in hundredths, and its currency (`USD`), or its symbol where
/// only a store's own words gave it (`$`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    pub hundredths: u64,
    pub currency: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prices {
    /// Each store's price now, cheapest first.
    pub deals: Vec<Deal>,
    /// The lowest it has ever been, where known; and in the last year and three months.
    pub lowest_ever: Option<Low>,
    pub lowest_year: Option<Money>,
    pub lowest_three_months: Option<Money>,
    pub credit: Credit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deal {
    pub store: String,
    pub price: Money,
    /// Its usual price at that store.
    pub regular: Money,
    /// Out of a hundred.
    pub cut: u8,
    /// The lowest it has been at that store, where known.
    pub store_low: Option<Money>,
    /// Where to buy it: the place's own link, as it must be used.
    pub link: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Low {
    pub price: Money,
    /// The store, where known.
    pub store: String,
    /// When: `2025-09-17`, where known.
    pub date: String,
}

/// The game's prices, from IsThereAnyDeal with the person's key; none without one.
pub fn prices(http: &dyn Http, ids: &Ids, ask: &super::Ask) -> Result<Option<Prices>> {
    let Some((steam, matched)) = &ids.steam else { return Ok(None) };
    if !steam.chars().all(|c| c.is_ascii_digit()) {
        return Ok(None);
    }
    match ask.itad_key.as_deref().map(str::trim).filter(|key| !key.is_empty() && !key.contains(char::is_whitespace)) {
        Some(key) => itad(http, steam, *matched, key, &ask.country),
        None => Ok(None),
    }
}

fn itad(http: &dyn Http, steam: &str, matched: Matched, key: &str, country: &str) -> Result<Option<Prices>> {
    let country = crate::region::country(country).unwrap_or_else(|| "US".to_string());
    // The key is in the address: asked privately, never kept.
    let lookup: Value = serde_json::from_str(
        &http.get_private(&format!("{ITAD}/games/lookup/v1?key={}&appid={steam}", url_encode(key)))?,
    )?;
    if lookup.get("found").and_then(Value::as_bool) != Some(true) {
        return Ok(None);
    }
    let (Some(id), slug) = (
        lookup.pointer("/game/id").and_then(Value::as_str),
        lookup.pointer("/game/slug").and_then(Value::as_str).unwrap_or_default(),
    ) else {
        return Ok(None);
    };
    let body = serde_json::json!([id]).to_string();
    let url = format!("{ITAD}/games/prices/v3?key={}&country={country}", url_encode(key));
    if super::waiting(http, &url) {
        return Err(Error::RateLimited { source: "IsThereAnyDeal", hint: String::new() });
        // (not shown)
    }
    let answer: Value = serde_json::from_str(&http.post_json(&url, &body)?)?;
    Ok(read_itad(&answer, slug, matched))
}

fn money(value: &Value) -> Option<Money> {
    let hundredths = value.get("amountInt").and_then(Value::as_u64)?;
    let currency = value.get("currency").and_then(Value::as_str)?.to_string();
    Some(Money { hundredths, currency })
}

/// IsThereAnyDeal's answer for one game.
pub fn read_itad(answer: &Value, slug: &str, matched: Matched) -> Option<Prices> {
    let game = answer.as_array()?.first()?;
    let mut deals: Vec<Deal> = game
        .get("deals")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|deal| {
            Some(Deal {
                store: deal.pointer("/shop/name")?.as_str()?.to_string(),
                price: money(deal.get("price")?)?,
                regular: money(deal.get("regular")?)?,
                cut: deal.get("cut").and_then(Value::as_u64).map_or(0, |cut| cut.min(100) as u8),
                store_low: deal.get("storeLow").and_then(money),
                link: deal.get("url")?.as_str().filter(|url| url.starts_with("https://"))?.to_string(),
            })
        })
        .collect();
    deals.sort_by_key(|deal| deal.price.hundredths);
    let low = |span: &str| game.pointer(&format!("/historyLow/{span}")).and_then(money);
    let page = if slug.is_empty() {
        "https://isthereanydeal.com/".to_string()
    } else {
        format!("https://isthereanydeal.com/game/{slug}/info/")
    };
    Some(Prices {
        deals,
        lowest_ever: low("all").map(|price| Low { price, store: String::new(), date: String::new() }),
        lowest_year: low("y1"),
        lowest_three_months: low("m3"),
        credit: Credit::new("IsThereAnyDeal", page, ITAD_TERMS, matched),
    })
}

/// `2025-09-17` for a Unix time.
pub(super) fn day_of(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// What the person has seen a favourite cost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// The lowest, as its store worded it ("$9.99"), and on what day.
    pub lowest: String,
    pub lowest_on: String,
    /// One price a day, oldest first, at most a year's: (day, as the store worded it).
    pub history: Vec<(String, String)>,
}

/// The kept record: by app, one price a day as (day number, hundredths, the store's words).
type Record = BTreeMap<String, Vec<(u64, u64, String)>>;

/// The most days kept for one app.
const KEPT_DAYS: usize = 366;

/// Note what an app costs now, as its store words it ("$9.99", "9,99€", "Free"), in the
/// record `file`. Called each time a favourite's price is asked anyway (the price
/// watch): nothing more is asked for it. One price a day is kept, the day's lowest.
pub fn note(file: &Path, app: &str, price: &str, now: u64) -> Result<()> {
    let Some((hundredths, _)) = amount(price) else { return Ok(()) };
    let mut record: Record =
        std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let day = now / 86_400;
    let days = record.entry(app.to_string()).or_default();
    match days.last_mut() {
        Some(last) if last.0 == day => {
            if hundredths < last.1 {
                *last = (day, hundredths, price.trim().to_string());
            }
        }
        _ => days.push((day, hundredths, price.trim().to_string())),
    }
    if days.len() > KEPT_DAYS {
        let extra = days.len() - KEPT_DAYS;
        days.drain(..extra);
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = file.with_extension("part");
    std::fs::write(&partial, serde_json::to_vec(&record)?)?;
    std::fs::rename(&partial, file)?;
    Ok(())
}

/// What the record says of an app: the lowest seen, and the history.
pub fn seen(file: &Path, app: &str) -> Option<Seen> {
    let record: Record = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let days = record.get(app).filter(|days| !days.is_empty())?;
    // The lowest; of equals, the latest.
    let lowest = days.iter().rev().min_by_key(|(_, hundredths, _)| *hundredths)?;
    Some(Seen {
        lowest: lowest.2.clone(),
        lowest_on: day_of(lowest.0 * 86_400),
        history: days.iter().map(|(day, _, said)| (day_of(day * 86_400), said.clone())).collect(),
    })
}

/// A price as a store words it, in hundredths, with whatever names its money: "$9.99"
/// is (999, "$"), "1.299,00 €" is (129900, "€"), "¥1,980" is (198000, "¥"). "Free" is
/// nothing: not a price that can be compared.
pub fn amount(said: &str) -> Option<(u64, String)> {
    let digits: String = said.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    let digits = digits.trim_matches(['.', ',']);
    if !digits.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let symbol: String =
        said.chars().filter(|c| !c.is_ascii_digit() && !matches!(c, '.' | ',' | ' ' | '\u{a0}')).collect();
    // A separator with exactly two digits after it, last, is the decimal one.
    let (whole, part) = match digits.rfind(['.', ',']) {
        Some(at) if digits.len() - at - 1 == 2 => (&digits[..at], &digits[at + 1..]),
        _ => (digits, "00"),
    };
    let whole: String = whole.chars().filter(char::is_ascii_digit).collect();
    let whole: u64 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    Some((whole.checked_mul(100)?.checked_add(part.parse().ok()?)?, symbol))
}
