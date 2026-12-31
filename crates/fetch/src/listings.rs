//! Physical copies for sale: a game on a disc or a cartridge, a film on Blu-ray, an
//! album on vinyl or CD, each with its shop, its price and the way there.
//!
//! The shops are asked through Crumpet's server (see [`crate::server`]), because the
//! catalogs that know them want a key that has to stay secret. `GET {server}/v1/listings?q=…&country=CA&currency=CAD` answers
//!
//! ```json
//! {"listings": [{"title": "Example Quest - Nintendo Switch", "seller": "Example Games",
//!   "price": {"amount": 4499, "currency": "CAD"}, "usual": {"amount": 5999, "currency": "CAD"},
//!   "condition": "new", "link": "https://…", "picture": "https://…", "from": "Shopify",
//!   "shipping": [{"name": "Standard", "amount": 599, "currency": "CAD"}]}]}
//! ```
//!
//! with amounts in the currency's own smallest unit. What the server passes on is what
//! the shops wrote, so it is sorted out here ([`read`]): another thing of the same name,
//! a code to download, the sequel and a price in money far from the person's are left out.
//!
//! Shopify's terms let a price be kept ten minutes. The server keeps an answer three and this
//! seven ([`KEPT`]), in memory only: nothing of it reaches the disk. A client takes the prices
//! off its screen then too ([`Asked::left`]). The links go out as
//! they came, since they say which app sent the person.

use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::meta::prices::Money;
use crate::model::{AppSummary, SourceKind};
use crate::told::{Action, Told};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// How long an answer is kept, in memory.
pub const KEPT: Duration = Duration::from_secs(7 * 60);

/// The largest answer that is read, and the largest picture.
const LARGEST_ANSWER: u64 = 2 << 20;
const LARGEST_PICTURE: u64 = 4 << 20;

/// The most listings that are read of one answer.
const MOST: usize = 60;

/// What is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Game,
    Film,
    Album,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub kind: Kind,
    /// Its name, as its page has it.
    pub title: String,
    /// Who made it, where that is needed to tell it from others: an album's artist.
    pub by: String,
    pub year: Option<u16>,
    /// The country it is to be sent to, as two capital letters.
    pub country: String,
}

impl Wanted {
    /// What to look for on the page of an app: a game that a shop for games has. None for
    /// anything else: nobody presses a music player on a disc, a free board game would find
    /// boxes that have nothing to do with it, and nothing for adults is looked for.
    pub fn of(app: &AppSummary, country: &str) -> Option<Wanted> {
        let sold =
            app.id.source.has_only_games() || (app.id.source == SourceKind::MicrosoftStore && app.game_kind.is_some());
        (sold && !app.adult && !app.restricted && !words(&app.name).is_empty()).then(|| Wanted {
            kind: Kind::Game,
            title: app.name.clone(),
            by: String::new(),
            year: None,
            country: country.to_string(),
        })
    }
}

/// One copy for sale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    /// As its shop calls it.
    pub title: String,
    pub seller: String,
    pub price: Money,
    /// What it usually costs there, where it is on sale, and how much is off in percent.
    pub usual: Option<(Money, u8)>,
    /// The least its shop says sending it costs. None where it does not say.
    pub shipping: Option<Money>,
    pub condition: Condition,
    /// What it is on or for: "PlayStation 5", "Blu-ray", "Vinyl". "" where nothing says.
    pub format: &'static str,
    /// The shop's page of it. To be opened exactly as it is.
    pub link: String,
    /// Its picture, which belongs to this listing and is shown nowhere else.
    pub picture: String,
    /// The catalog it came through: "Shopify".
    pub from: String,
}

/// What its shop says of a copy's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    New,
    Used,
    /// Nothing, which many shops do. To be shown as nothing, and not as new.
    Unsaid,
}

/// What was found, and when: its prices may be shown for as long as [`Asked::left`] says.
#[derive(Debug, Clone)]
pub struct Found {
    pub listings: Vec<Listing>,
    pub asked: Asked,
}

/// When the shops were asked, by two clocks: the one that only goes on stands still while a
/// device sleeps, and the other may be set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    steady: Instant,
    clock: SystemTime,
}

impl Asked {
    pub fn now() -> Asked {
        Asked { steady: Instant::now(), clock: SystemTime::now() }
    }

    /// So long ago, all of it slept through.
    pub fn before(asleep: Duration) -> Asked {
        let now = Asked::now();
        Asked { clock: now.clock.checked_sub(asleep).unwrap_or(now.clock), ..now }
    }

    /// How much longer the prices may be shown: nothing once [`KEPT`] has passed.
    pub fn left(&self) -> Duration {
        self.left_at(Asked::now())
    }

    fn left_at(&self, now: Asked) -> Duration {
        let steady = now.steady.saturating_duration_since(self.steady);
        let clock = now.clock.duration_since(self.clock).unwrap_or_default();
        KEPT.saturating_sub(steady.max(clock))
    }
}

/// The words a search is made of.
fn question(wanted: &Wanted) -> String {
    let title = plain_title(&wanted.title);
    let year = wanted.year.map(|year| format!(" {year}")).unwrap_or_default();
    let by = wanted.by.trim();
    let said = match wanted.kind {
        Kind::Game => format!("{title} video game"),              // (not shown)
        Kind::Film => format!("{title}{year} Blu-ray 4K DVD"),    // (not shown)
        Kind::Album => format!("{title} {by} vinyl CD cassette"), // (not shown)
    };
    said.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(150).collect()
}

/// The last answers, so that going back to a page asks nothing again.
static ANSWERS: Mutex<Vec<(String, Asked, String)>> = Mutex::new(Vec::new());

/// The copies for sale that can be sent to the person, the likeliest first.
pub fn find(http: &dyn Http, server: &str, wanted: &Wanted) -> Result<Found> {
    find_at(http, server, wanted, Asked::now())
}

fn find_at(http: &dyn Http, server: &str, wanted: &Wanted, now: Asked) -> Result<Found> {
    let country = crate::region::country(&wanted.country).unwrap_or_else(|| "US".to_string());
    if words(&wanted.title).is_empty() {
        return Ok(Found { listings: Vec::new(), asked: now });
    }
    let url = format!(
        "{server}/v1/listings?q={}&country={country}&currency={}",
        url_encode(&question(wanted)),
        money_of(&country)
    );
    let kept = {
        let mut answers = ANSWERS.lock().unwrap_or_else(|e| e.into_inner());
        answers.retain(|(_, when, _)| !when.left_at(now).is_zero());
        answers.iter().find(|(of, _, _)| *of == url).map(|(_, when, said)| (*when, said.clone()))
    };
    if let Some((when, said)) = kept {
        return Ok(Found { listings: read(&said, wanted)?, asked: when });
    }
    // (Past the ordinary cache, which would keep it on the disk, for longer than a price may
    // be kept; and from this server only, wherever it would send one on to.)
    let own = format!("{server}/");
    let said = http.get_only_now(&url, &|at| at.starts_with(&own), LARGEST_ANSWER).map_err(trouble)?;
    let said = String::from_utf8_lossy(&said).into_owned();
    // (Kept once it has been read: "Try again" is not to read the same nonsense again.)
    let listings = read(&said, wanted)?;
    let mut answers = ANSWERS.lock().unwrap_or_else(|e| e.into_inner());
    answers.push((url, now, said));
    let extra = answers.len().saturating_sub(20);
    answers.drain(..extra);
    Ok(Found { listings, asked: now })
}

/// The picture of a listing, for its row and in memory only: it is the shop's. Its address is
/// what a stranger wrote, so only a website is asked, wherever it leads on to: nothing in the
/// person's home, and nobody they are signed in to.
pub fn picture(http: &dyn Http, listing: &Listing) -> Result<Vec<u8>> {
    http.get_only_now(&listing.picture, &crate::recipe::on_a_website, LARGEST_PICTURE)
}

/// What to say when the server gave no listings.
fn trouble(error: Error) -> Error {
    match error {
        Error::Status { code: 429, .. } | Error::RateLimited { .. } => {
            Told::new("The server is busy. Try again in a minute.").action(Action::TryAgain).into()
        }
        // (Its own words for "not possible here": it has no key, or one that was refused.)
        Error::Status { code: 501, .. } => {
            Told::new("This server has no key that works, so it cannot ask the shops.").into()
        }
        Error::Status { code: 500..=599, .. } => {
            Told::new("The shops did not answer. Try again in a minute.").action(Action::TryAgain).into()
        }
        // (And one that would send us somewhere else.)
        Error::Status { .. } | Error::NotFound(_) | Error::Told(_) => {
            Told::new("This server gives no listings.").detail(error.to_string()).into()
        }
        other => other,
    }
}

#[derive(Deserialize)]
struct Amount {
    amount: u64,
    currency: String,
}

#[derive(Deserialize)]
struct Sending {
    #[serde(default)]
    name: String,
    #[serde(flatten)]
    cost: Amount,
}

#[derive(Deserialize)]
struct Given {
    title: String,
    #[serde(default)]
    seller: String,
    price: Amount,
    usual: Option<Amount>,
    #[serde(default)]
    shipping: Vec<Sending>,
    #[serde(default)]
    condition: String,
    link: String,
    #[serde(default)]
    picture: String,
    #[serde(default)]
    from: String,
}

/// The server's answer, sorted out: only what is the thing itself, on something one can
/// hold. In the person's own money first, then what is plainly it before what may be
/// another edition, then the cheapest, with what sending it costs where that is known;
/// and then all that is on one format together, those that name none last.
pub fn read(answer: &str, wanted: &Wanted) -> Result<Vec<Listing>> {
    let answer: Value = serde_json::from_str(answer).unwrap_or_default();
    let given = answer.get("listings").and_then(Value::as_array).ok_or_else(|| {
        Error::from(Told::new("This server gives no listings.").action(Action::TryAgain))
        // (said above too)
    })?;
    let country = crate::region::country(&wanted.country).unwrap_or_else(|| "US".to_string());
    let own = money_of(&country);
    let mut found: Vec<(bool, Listing)> = Vec::new();
    // (One listing that makes no sense takes none of the others with it.)
    for given in given.iter().take(MOST).filter_map(|one| Given::deserialize(one).ok()) {
        let Some((plain, listing)) = look_at(given, wanted, own) else { continue };
        let again = |known: &Listing| {
            (&known.title, &known.seller, &known.price) == (&listing.title, &listing.seller, &listing.price)
        };
        if !found.iter().any(|(_, known)| again(known)) {
            found.push((plain, listing));
        }
    }
    found.sort_by_key(|(plain, listing)| {
        let sent = listing.shipping.as_ref().map_or(0, |cost| cost.hundredths);
        (listing.price.currency != own, !plain, listing.price.hundredths.saturating_add(sent))
    });
    let mut formats: Vec<&str> = Vec::new();
    for (_, listing) in &found {
        if !listing.format.is_empty() && !formats.contains(&listing.format) {
            formats.push(listing.format);
        }
    }
    let place =
        |listing: &Listing| formats.iter().position(|format| *format == listing.format).unwrap_or(formats.len());
    let mut found: Vec<Listing> = found.into_iter().map(|(_, listing)| listing).collect();
    found.sort_by_key(place);
    Ok(found)
}

/// One listing, where it is what was asked for; and whether nothing in its name says it
/// may be another edition.
fn look_at(given: Given, wanted: &Wanted, own: &str) -> Option<(bool, Listing)> {
    let title = tidy(&given.title, 200);
    let seller = tidy(&given.seller, 80);
    let price = money(&given.price).filter(|price| price.hundredths > 0)?;
    // Money most people can place, or none: a price in dinars says little in Canada.
    if price.currency != own && !["USD", "EUR", "GBP"].contains(&price.currency.as_str()) {
        return None;
    }
    let web = |url: &str| url.starts_with("https://") && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    if title.is_empty() || !web(&given.link) {
        return None;
    }
    let said = words(&title);
    let name = words(plain_title(&wanted.title));
    let at = said.windows(name.len().max(1)).position(|some| some == name.as_slice())?;
    let after = &said[at + name.len()..];
    let format = format_of(wanted.kind, &title);
    // The next one in the series: "Hades" is not "Hades II". (An album's "2 LP" is.)
    let next = |word: &String| word == "x" || (word.len() < 3 && is_number(word));
    if wanted.kind != Kind::Album && after.first().is_some_and(next) {
        return None;
    }
    let mut rest = said[..at].to_vec();
    rest.extend_from_slice(after);
    if !can_be_held(wanted.kind, &rest, format, &seller) || !is_the_thing(wanted.kind, &rest) {
        return None;
    }
    // (Where nothing says what it is on, only its bare name will do: "Example Quest candle"
    // has the name in it too.)
    let by = words(&wanted.by);
    if format.is_empty() && !rest.iter().all(|word| is_plain(word) || is_edition(word) || by.contains(word)) {
        return None;
    }
    if wanted.kind == Kind::Album && !wanted.by.trim().is_empty() {
        // (By its artist, said in the title or by a shop of the artist's own. Two shops in
        // three write both; one that names nobody is let through, with the unsure.)
        let named = |among: &[String]| by.iter().all(|word| among.contains(word));
        if !named(&rest) && !named(&words(&seller)) && rest.iter().any(|word| !is_plain(word)) {
            return None;
        }
    }
    let (before, after_it) = around_the_name(&title, &name);
    // (A colour is a record's. Before a film's name it makes another film of it.)
    let known_before = |word: &String| {
        is_plain(word)
            || by.contains(word)
            || (wanted.kind == Kind::Game && RANGES.contains(&word.as_str()))
            || (is_edition(word) && (wanted.kind == Kind::Album || !is_colour(word)))
    };
    // (What a shop says of the sale it says at the end. "Only Example Night" is a film.)
    let known = |word: &String| known_before(word) || SALE.contains(&word.as_str());
    // "Beyond Example Quest", "Example Quest Nightfall" and "Example Quest - Nightfall PS5" are
    // other games, "Example Quest Nightfall Edition" is not. Better a copy too few than another
    // game's on this one's page, so a word nobody knows is taken for its name, even where it is
    // only a maker's or a shop's. (Records have no next one.) What follows an edition is what
    // comes with it.
    let an_edition = |part: &Vec<String>| part.iter().any(|word| EDITION.contains(&word.as_str()));
    let last = after_it.iter().position(an_edition).map_or(after_it.len(), |at| at + 1);
    let of_it = after_it[..last]
        .iter()
        .all(|part| is_of_it(part, &known) && !names_another(part, wanted.kind == Kind::Game && !an_edition(part)));
    // (And "Super Example Quest" is one that nobody would call an edition.)
    let greater = |word: &String| ["super", "ultra", "ultimate", "special"].contains(&word.as_str());
    let greater = wanted.kind == Kind::Game && before.iter().any(greater) && !an_edition(&before);
    // ("New Example Quest" is another as well, "New! Example Quest" is not.)
    let another = greater || (wanted.kind == Kind::Game && is_called_new(&title, &wanted.title, &name));
    if wanted.kind != Kind::Album && (another || !before.iter().all(known_before) || !of_it) {
        return None;
    }
    // ("Example Film: Part Two", wherever the title says so.)
    let a_part = |word: &String| ["part", "parte", "partie", "teil", "chapter", "sequel"].contains(&word.as_str()); // (not shown)
    if wanted.kind == Kind::Film && rest.iter().any(a_part) {
        return None;
    }
    let plain = after_it.first().is_none_or(|part| part.iter().all(|word| is_plain(word)))
        && !(wanted.kind == Kind::Game && format.is_empty())
        && at <= 4;
    // (Not by its maker's name: "Loose Ends" is a band.)
    let mut said = rest.clone();
    if let Some(at) = said.windows(by.len().max(1)).position(|some| some == by.as_slice()) {
        said.drain(at..at + by.len());
    }
    let not = |at: usize| at > 0 && ["never", "not", "un"].contains(&said[at - 1].as_str()); // (not shown)
    let used = given.condition == "used"
        || said.iter().enumerate().any(|(at, word)| is_used(word) && !not(at))
        || said.windows(2).any(|two| USED_IN_TWO.iter().any(|used| two == used));
    // (Nobody tests a new one, or says how well it was kept: that shop's "new" is not passed on.)
    // ("Game Only" may be without its box, or "PS5 Game - Only on PlayStation".)
    let handled = said.iter().any(|word| ["tested", "working", "condition"].contains(&word.as_str())) // (not shown)
        || said.windows(2).any(|two| two == ["game", "only"]);
    let condition = match given.condition.as_str() {
        _ if used => Condition::Used,
        "new" if !handled => Condition::New,
        _ => Condition::Unsaid,
    };
    let usual = given.usual.as_ref().and_then(money).and_then(|usual| {
        // (Some shops write nonsense there: a price a hundred times what it was.)
        let off = 100u64.checked_sub((price.hundredths.saturating_mul(100)).div_ceil(usual.hundredths.max(1)))?;
        (usual.currency == price.currency && (1..=90).contains(&off)).then_some((usual, off as u8))
    });
    let shipping = given
        .shipping
        .iter()
        // (Nothing to pay is mostly fetching it from the shop oneself: not said.)
        .filter(|way| !fetched(&way.name))
        .filter_map(|way| money(&way.cost))
        .filter(|cost| cost.hundredths > 0 && cost.currency == price.currency)
        .min_by_key(|cost| cost.hundredths);
    // Hardly any game for a PC is sold in a box now: without a word of one, or what it costs
    // to send, "- PC" is mostly a code that comes by mail.
    const IN_A_BOX: &[&str] = &["disc", "dvd", "cd", "box", "boxed", "sealed", "physical", "cib", "used", "preowned"];
    if format == "PC" && shipping.is_none() && !rest.iter().any(|word| IN_A_BOX.contains(&word.as_str())) {
        return None;
    }
    let picture = if web(&given.picture) { given.picture } else { String::new() };
    let listing = Listing {
        title,
        seller,
        price,
        usual,
        shipping,
        condition,
        format,
        link: given.link,
        picture,
        from: tidy(&given.from, 40),
    };
    Some((plain, listing))
}

/// An amount in hundredths, from one in its currency's smallest unit (ISO 4217): a yen
/// has none smaller, a Kuwaiti dinar has a thousand.
fn money(given: &Amount) -> Option<Money> {
    let currency = given.currency.trim().to_ascii_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let hundredths = match currency.as_str() {
        whole if smallest_is_whole(whole) => given.amount.checked_mul(100)?,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => given.amount / 10,
        _ => given.amount,
    };
    Some(Money { hundredths, currency })
}

/// A price in words for somebody in `country`: their own money as they are used to seeing
/// it, any other by its code. "$20" would be read as twenty of their own dollars.
pub fn price(of: &Money, country: &str) -> String {
    let own = money_of(&crate::region::country(country).unwrap_or_else(|| "US".to_string()));
    let (whole, part) = (of.hundredths / 100, of.hundredths % 100);
    let whole_only = smallest_is_whole(&of.currency);
    if of.currency == own && !whole_only {
        return crate::region::money(of.hundredths, &of.currency);
    }
    if whole_only {
        return format!("{whole} {}", of.currency);
    }
    format!("{whole}.{part:02} {}", of.currency)
}

/// Has a currency nothing smaller than its one (a yen)?
fn smallest_is_whole(currency: &str) -> bool {
    [
        "BIF", "CLP", "DJF", "GNF", "ISK", "JPY", "KMF", "KRW", "PYG", "RWF", "UGX", "UYI", "VND", "VUV", "XAF", "XOF",
        "XPF",
    ]
    .contains(&currency)
}

/// The money a country's shops ask for. (More countries than [`crate::region::currency_of`]
/// has, which lists what GOG sells in.)
fn money_of(country: &str) -> &'static str {
    match country {
        "AE" => "AED",
        "AR" => "ARS",
        "BG" | "ME" | "XK" => "EUR",
        "CL" => "CLP",
        "CO" => "COP",
        "CZ" => "CZK",
        "HK" => "HKD",
        "HU" => "HUF",
        "ID" => "IDR",
        "IL" => "ILS",
        "IN" => "INR",
        "IS" => "ISK",
        "JP" => "JPY",
        "KR" => "KRW",
        "KW" => "KWD",
        "MX" => "MXN",
        "MY" => "MYR",
        "PH" => "PHP",
        "RO" => "RON",
        "SA" => "SAR",
        "SG" => "SGD",
        "TH" => "THB",
        "TR" => "TRY",
        "TW" => "TWD",
        "VN" => "VND",
        "ZA" => "ZAR",
        other => crate::region::currency_of(other),
    }
}

/// Words on one line, without what a shop dresses its name up with, at most `most` letters.
fn tidy(said: &str, most: usize) -> String {
    let plain: String = said
        .chars()
        .map(|c| match c as u32 {
            // Mathematical letters and digits (𝙂𝙖𝙢𝙚𝙨), which few fonts have.
            code @ 0x1D400..=0x1D6A3 => {
                let at = ((code - 0x1D400) % 52) as u8;
                char::from(if at < 26 { b'A' + at } else { b'a' + at - 26 })
            }
            code @ 0x1D7CE..=0x1D7FF => char::from(b'0' + ((code - 0x1D7CE) % 10) as u8),
            _ if c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}') => ' ',
            _ => c,
        })
        .collect();
    let line = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", line[..at].trim_end()),
        None => line,
    }
}

/// A name in words that can be compared: small letters, "II" and "two" as 2.
fn words(said: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let mut word = String::new();
    for c in said.chars().chain([' ']) {
        match c {
            '\'' | '’' | '‘' | '`' | '™' | '®' | '©' => {}
            '&' => {
                all.extend((!word.is_empty()).then(|| std::mem::take(&mut word)));
                all.push("and".to_string());
            }
            _ if c.is_alphanumeric() => word.extend(c.to_lowercase()),
            _ => all.extend((!word.is_empty()).then(|| std::mem::take(&mut word))),
        }
        // (One console, not a "U" that may be a game's.)
        if all.ends_with(&["wii".to_string(), "u".to_string()]) {
            all.truncate(all.len() - 2);
            all.push("wiiu".to_string());
        }
    }
    let numbered = |word: String| {
        let number = match word.as_str() {
            "ii" | "two" => "2",
            "iii" | "three" => "3",
            "iv" | "four" => "4",
            "v" | "five" => "5",
            "vi" | "six" => "6",
            "vii" | "seven" => "7",
            "viii" | "eight" => "8",
            "ix" | "nine" => "9",
            _ => return word,
        };
        number.to_string()
    };
    all.into_iter().map(numbered).collect()
}

fn is_number(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| c.is_ascii_digit())
}

/// A title without the edition a digital shop sells it as: "Example Quest: Complete
/// Edition" is looked for as "Example Quest".
fn plain_title(title: &str) -> &str {
    let title = title.trim();
    let low = title.to_ascii_lowercase();
    if !low.ends_with("edition") {
        return title;
    }
    match title.rfind([':', '-', '–', '—']) {
        Some(at) if at > 0 => title[..at].trim_end_matches([' ', ':', '-', '–', '—']),
        _ => title,
    }
}

/// What a listing says it is on or for, as its maker writes that.
fn format_of(kind: Kind, title: &str) -> &'static str {
    // (Read without spaces and signs: "Blu-Ray", "BluRay" and "Blu Ray" are one.)
    let low: String = title.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    let all = words(title);
    let word = |one: &str| all.iter().any(|word| word == one);
    let has = |some: &str| low.contains(some);
    match kind {
        Kind::Game => {
            if has("switch2") || has("switchtwo") || has("nsw2") {
                "Nintendo Switch 2" // (not shown) a name, the same in every language
            } else if word("switch") || word("nsw") || word("swi") {
                "Nintendo Switch" // (not shown) a name, the same in every language
            } else if has("ps5") || has("playstation5") {
                "PlayStation 5"
            } else if has("ps4") || has("playstation4") {
                "PlayStation 4"
            } else if has("ps3") || has("playstation3") {
                "PlayStation 3"
            } else if has("ps2") || has("playstation2") {
                "PlayStation 2"
            } else if has("vita") {
                "PlayStation Vita" // (not shown) a name, the same in every language
            } else if has("psp") {
                "PSP"
            } else if has("xbox360") {
                "Xbox 360"
            } else if has("seriesx") || has("xboxseries") {
                "Xbox Series X|S"
            } else if has("xboxone") {
                "Xbox One" // (not shown) a name, the same in every language
            } else if has("xbox") {
                "Xbox"
            } else if has("wiiu") {
                "Wii U"
            } else if word("wii") {
                "Wii"
            } else if has("3ds") {
                "Nintendo 3DS"
            } else if word("pc") || has("windows") {
                "PC"
            } else {
                ""
            }
        }
        Kind::Film => {
            if word("4k") || has("uhd") || has("ultrahd") {
                "4K Ultra HD" // (not shown) a name, the same in every language
            } else if has("bluray") {
                "Blu-ray"
            } else if word("dvd") {
                "DVD"
            } else {
                ""
            }
        }
        Kind::Album => {
            let disc = |word: &String, on: &str| word == on || word.strip_suffix(on).is_some_and(is_number);
            if has("vinyl") || all.iter().any(|word| disc(word, "lp")) {
                "Vinyl"
            } else if has("cassette") {
                "Cassette"
            } else if all.iter().any(|word| disc(word, "cd")) {
                "CD"
            } else {
                ""
            }
        }
    }
}

/// Is it a thing, not a code, a key or an account? `rest` is what its shop's title says
/// beside the name. (A film's disc often comes with a code for a download too, and a
/// record with a card: those that name a disc are let be.)
fn can_be_held(kind: Kind, rest: &[String], format: &str, seller: &str) -> bool {
    const CODES: &[&str] = &[
        "key",
        "keys",
        "code",
        "codes",
        "account",
        "accounts",
        "download",
        "downloads",
        "downloadable",
        "digital",
        "digitales",
        "digitale",
        "dlc",
        "steam",
        "eshop",
        "psn",
        "activation",
        "giftcard",
        "streaming",
        "mp3",
        "flac",
    ];
    let seller = seller.to_lowercase();
    let sells_codes = seller.ends_with("keys") || seller.contains("digitales") || seller.contains("cdkey");
    let coded =
        rest.iter().any(|word| CODES.contains(&word.as_str())) || rest.windows(2).any(|two| two == ["xbox", "live"]);
    !sells_codes && (!coded || (kind != Kind::Game && !format.is_empty()))
}

/// Is it the game, the film or the record, not something made of it?
fn is_the_thing(kind: Kind, rest: &[String]) -> bool {
    const NEVER: &[&str] = &[
        "plush",
        "plushie",
        "shirt",
        "tshirt",
        "tee",
        "hoodie",
        "mug",
        "keychain",
        "skin",
        "skins",
        "decal",
        "mousepad",
        "costume",
        "cosplay",
        "funko",
        "amiibo",
        "controller",
        "boardgame",
        "jigsaw",
        "puzzle",
        "wallpaper",
        "tapestry",
        "necklace",
        "lanyard",
        "sheet",
        "repro",
        "reproduction",
        "replica",
        "bootleg",
    ];
    // Made of it, unless it is an edition that comes with one.
    const SELDOM: &[&str] = &[
        "figure",
        "figurine",
        "statue",
        "poster",
        "print",
        "artbook",
        "book",
        "guide",
        "novel",
        "comic",
        "manga",
        "soundtrack",
        "ost",
        "vinyl",
        "lp",
        "sticker",
        "stickers",
        "pin",
        "steelbook",
        "cards",
        "dvd",
    ];
    let has = |some: &[&str]| rest.iter().any(|word| some.contains(&word.as_str()));
    let said = |two: [&str; 2]| rest.windows(2).any(|some| some == two);
    let only_part = [
        ["case", "only"],
        ["box", "only"],
        ["manual", "only"],
        ["cover", "only"],
        ["steelbook", "only"],
        ["sleeve", "only"],
        ["no", "game"],
        ["no", "disc"],
        ["not", "included"],
        ["empty", "case"],
        ["empty", "box"],
        ["replacement", "case"],
    ];
    if only_part.into_iter().any(said) {
        return false;
    }
    match kind {
        Kind::Game => {
            !has(NEVER)
                && !said(["board", "game"])
                && !said(["card", "game"])
                && !said(["t", "shirt"])
                && (!has(SELDOM) || has(&["edition"]))
        }
        Kind::Film => {
            !has(NEVER)
                && !has(&[
                    "figure",
                    "figurine",
                    "statue",
                    "poster",
                    "book",
                    "novel",
                    "soundtrack",
                    "ost",
                    "vinyl",
                    "lp",
                ])
        }
        Kind::Album => !has(NEVER) && !has(&["poster", "print", "book", "songbook", "tab", "dvd"]),
    }
}

/// Is all of this known, but for an edition's own name and what comes with the thing? In
/// "Nightfall Edition" the first word is that name, in "Nightfall Standard Edition" it is
/// another game's: a name stands right beside the word. It is one word: with two, as in
/// "Nightfall Seekers Edition", the first is mostly the other game.
fn is_of_it(part: &[String], known: &dyn Fn(&String) -> bool) -> bool {
    let with = |word: &String| ["with", "avec", "con", "com", "mit", "includes", "including"].contains(&word.as_str());
    let part = &part[..part.iter().position(with).unwrap_or(part.len())];
    let mut fine: Vec<bool> = part.iter().map(known).collect();
    for at in 0..part.len() {
        let word = part[at].as_str();
        let named = |at: &usize| !known(&part[*at]);
        if NAMED_AFTER.contains(&word) {
            (at + 1..part.len()).take_while(named).take(1).for_each(|at| fine[at] = true);
        } else if EDITION.contains(&word) {
            // ("Nightfall Edition Standard" is French, and that game's own.)
            let kind = |word: &String| ["standard", "collector", "deluxe", "simple"].contains(&word.as_str());
            if !part.get(at + 1).is_some_and(kind) {
                (0..at).rev().take_while(named).take(1).for_each(|at| fine[at] = true);
            }
        }
    }
    fine.into_iter().all(|fine| fine)
}

/// Does this make another game's name, or another film's, of words a shop uses too? "Limited
/// Run" and "Open Box" are a shop's, "Example Run" is not. And without the word "edition"
/// (`bare`), "Example Quest Collection" is another game.
fn names_another(part: &[String], bare: bool) -> bool {
    const ONLY_WITH_IT: &[&str] = &["anniversary", "collection", "super", "master", "double"];
    let word = |at: usize| part.get(at).map(String::as_str);
    (bare && part.iter().any(|word| ONLY_WITH_IT.contains(&word.as_str())))
        || (0..part.len()).any(|at| match word(at) {
            Some("run") => at == 0 || word(at - 1) != Some("limited"),
            Some("open") => word(at + 1) != Some("box"),
            _ => false,
        })
}

/// Does "New" belong to the name? It does where nothing stands between them, but for "Brand
/// New", and for "NEW Example Quest", which is a shop shouting.
fn is_called_new(title: &str, wanted: &str, name: &[String]) -> bool {
    let all: Vec<&str> = title.split_whitespace().collect();
    all.windows(2).enumerate().any(|(at, two)| {
        // (It may be the first in a bracket or in quotes.)
        let new = two[0].trim_start_matches(|c: char| !c.is_alphanumeric());
        // (A name that is in capitals itself, as "DOOM" is, tells nothing: a shop's word then.)
        let small = |word: &str| word.chars().any(char::is_lowercase);
        let shouted = new == "NEW" && (small(two[1]) || !wanted.split_whitespace().next().is_some_and(small));
        new.eq_ignore_ascii_case("new")
            && !shouted
            && words(two[1]).first() == name.first()
            && !(at > 0 && all[at - 1].eq_ignore_ascii_case("brand"))
    })
}

/// Those of [`EDITION`] whose name comes after them: "Edición Nightfall".
const NAMED_AFTER: &[&str] =
    &["édition", "edición", "edicion", "edizione", "edição", "edicao", "versión", "versione", "versão"];

/// The ranges makers sell old games in: "PlayStation Hits", "Nintendo Selects".
const RANGES: &[&str] = &["hits", "greatest", "platinum", "selects"];

/// What shops say of a sale, and those ranges.
const SALE: &[&str] = &[
    "hits",
    "greatest",
    "platinum",
    "selects",
    "of",
    "shipping",
    "tested",
    "working",
    "authentic",
    "genuine",
    "condition",
    "good",
    "very",
    "great",
    "excellent",
    "like",
    "mint",
    "manual",
    "oled",
    "disk",
    "open",
    "fast",
    "same",
    "day",
    "stock",
    "run",
    "asia",
    "japan",
    "only",
    "rated",
    "seller",
];

/// "Edition", as shops write it in the languages Crumpet's apps speak.
const EDITION: &[&str] = &[
    "edition",
    "version",
    "pressing",
    "édition",
    "edición",
    "edicion",
    "edizione",
    "edição",
    "edicao",
    "ausgabe",
    "versión",
    "versione",
    "versão",
    "издание",
    "версия",
    "版",
    "エディション",
    "에디션",
    "إصدار",
];

/// "Used", the same way.
const USED: &[&str] = &[
    "used",
    "preowned",
    "secondhand",
    "refurbished",
    "preplayed",
    "preloved",
    "renewed",
    "opened",
    "loose",
    "reconditionné",
    "occasion",
    "doccasion",
    "usado",
    "usada",
    "seminuevo",
    "usato",
    "gebraucht",
    "gebrauchte",
    "gebrauchter",
    "gebrauchtes",
    "usagé",
    "usagée",
    "usados",
    "usadas",
    "seminovo",
    "中古",
    "二手",
    "중고",
];

/// Which edition it is, written in one word as Chinese, Japanese and Korean do: "通常版". Only
/// with the kinds there are: a sequel's name or "体験版", a demo, may stand there too.
fn is_kind_of_edition(word: &str) -> bool {
    const KINDS: &[&str] = &[
        "通常",
        "限定",
        "標準",
        "限量",
        "國際",
        "国際",
        "美",
        "中英文",
        "繁體中文",
        "アジア中文",
        "輸入",
        "アルティメット",
        "初回",
        "初回限定",
        "数量限定",
        "豪華",
        "豪华",
        "特別",
        "特装",
        "完全",
        "普通",
        "标准",
        "典藏",
        "中文",
        "繁中",
        "简中",
        "日",
        "日本",
        "日本語",
        "日文",
        "英文",
        "国",
        "港",
        "北米",
        "欧州",
        "海外",
        "アジア",
        "亚洲",
        "亞洲",
        "デラックス",
        "スタンダード",
        "スペシャル",
        "リミテッド",
        "コレクターズ",
        "디럭스",
        "스탠다드",
        "스페셜",
        "리미티드",
        "한정",
    ];
    // ("PS5版" is only what it is on, "PS5中文版" that and a kind. "PC版" is mostly a code.)
    let consoles = ["ps3", "ps4", "ps5", "switch2", "switch", "xbox"];
    ["版", "エディション", "에디션"].iter().filter_map(|edition| word.strip_suffix(edition)).any(|kind| {
        let bare = consoles.iter().find_map(|console| kind.strip_prefix(console));
        bare == Some("") || KINDS.contains(&bare.unwrap_or(kind))
    })
}

/// What a shop says in two words of one that was somebody's.
const USED_IN_TWO: &[[&str; 2]] = &[
    ["pre", "owned"],
    ["pre", "played"],
    ["pre", "loved"],
    ["ex", "rental"],
    ["second", "hand"],
    ["seconde", "main"],
    ["segunda", "mano"],
    ["open", "box"],
    ["like", "new"],
    ["disc", "only"],
    ["disk", "only"],
    ["cart", "only"],
    ["cartridge", "only"],
];

/// (Chinese, Japanese and Korean put nothing between words.)
fn is_used(word: &str) -> bool {
    USED.contains(&word) || ["中古", "二手", "중고"].iter().any(|used| word.contains(used))
}

/// The other words a title is made of besides a name, the same way: that it is a game, that
/// it is new, and the language it is in.
const PLAIN_ELSEWHERE: &[&str] = &[
    "jeu",
    "jeux",
    "vidéo",
    "video",
    "juego",
    "videojuego",
    "gioco",
    "videogioco",
    "jogo",
    "spiel",
    "игра",
    "游戏",
    "ゲーム",
    "게임",
    "لعبة",
    "गेम",
    "pour",
    "para",
    "per",
    "für",
    "fur",
    "для",
    "neuf",
    "neuve",
    "nouveau",
    "nuevo",
    "nueva",
    "nuovo",
    "novo",
    "neu",
    "новый",
    "новая",
    "全新",
    "新品",
    "새상품",
    "standard",
    "estándar",
    "estandar",
    "english",
    "englisch",
    "anglais",
    "inglés",
    "inglese",
    "french",
    "français",
    "francais",
    "französisch",
    "german",
    "deutsch",
    "deutsche",
    "spanish",
    "español",
    "espanol",
    "italian",
    "italiano",
    "portuguese",
    "português",
    "russian",
    "japanese",
    "korean",
    "chinese",
    "multi",
    "multilanguage",
    "multilingual",
    "language",
    "euro",
    "import",
];

/// A word that says nothing of which edition a thing is.
fn is_plain(word: &str) -> bool {
    const PLAIN: &[&str] = &[
        "a",
        "the",
        "for",
        "on",
        "by",
        "and",
        "new",
        "used",
        "sealed",
        "factory",
        "brand",
        "preowned",
        "pre",
        "owned",
        "order",
        "secondhand",
        "second",
        "hand",
        "refurbished",
        "complete",
        "in",
        "original",
        "cib",
        "game",
        "video",
        "videogame",
        "games",
        "disc",
        "cartridge",
        "physical",
        "copy",
        "standard",
        "edition",
        "import",
        "us",
        "usa",
        "eu",
        "uk",
        "jp",
        "pal",
        "ntsc",
        "region",
        "free",
        "nintendo",
        "switch",
        "playstation",
        "sony",
        "microsoft",
        "xbox",
        "series",
        "one",
        "x",
        "s",
        "pc",
        "windows",
        "wii",
        "wiiu",
        "3ds",
        "vita",
        "psp",
        "ps",
        "nsw",
        "swi",
        "blu",
        "ray",
        "bluray",
        "4k",
        "uhd",
        "ultra",
        "hd",
        "dvd",
        "vinyl",
        "lp",
        "cd",
        "cassette",
        "album",
        "record",
        "gram",
        "180g",
        "case",
    ];
    PLAIN.contains(&word)
        || PLAIN_ELSEWHERE.contains(&word)
        || is_used(word)
        || is_kind_of_edition(word)
        || EDITION.contains(&word)
        || is_number(word)
        || ["ps", "lp", "cd", "playstation", "switch", "nsw", "xbox"]
            .iter()
            .any(|on| word.strip_prefix(on).or_else(|| word.strip_suffix(on)).is_some_and(is_number))
}

/// A word of a special edition's name.
fn is_edition(word: &str) -> bool {
    const EDITIONS: &[&str] = &[
        "deluxe",
        "limitée",
        "limitada",
        "limitata",
        "especial",
        "speciale",
        "spéciale",
        "coleccionista",
        "day",
        "super",
        "limited",
        "special",
        "collectors",
        "collector",
        "ultimate",
        "definitive",
        "gold",
        "premium",
        "anniversary",
        "launch",
        "year",
        "goty",
        "remaster",
        "remastered",
        "extended",
        "directors",
        "cut",
        "criterion",
        "collection",
        "box",
        "set",
        "steelbook",
        "slipcover",
        "bonus",
        "mono",
        "stereo",
        "reissue",
        "remix",
        "half",
        "speed",
        "mastered",
        "master",
        "gatefold",
        "heavyweight",
        "picture",
        "double",
    ];
    EDITIONS.contains(&word)
        || is_colour(word)
        || ["st", "nd", "rd", "th"].iter().any(|end| word.strip_suffix(end).is_some_and(is_number))
}

/// A record's colour, as shops name it.
fn is_colour(word: &str) -> bool {
    ["colored", "coloured", "black", "white", "blue", "red", "clear"].contains(&word)
}

/// What stands around its name in a listing's title: straight before it, up to a dash or a
/// bracket, and each part of what comes after it. Not what is in brackets there: that is what
/// comes with it, or the languages it is in.
fn around_the_name(title: &str, name: &[String]) -> (Vec<String>, Vec<Vec<String>>) {
    // (A dash within a word, as in "Spider-Man", parts nothing.)
    let spaced = title.replace(" -", " –").replace("- ", "– ");
    let mut parts: Vec<(bool, Vec<String>)> = Vec::new();
    let mut bracketed = false;
    for part in spaced.split_inclusive(['(', ')', '[', ']', '|', '–', '—', '/', ',']) {
        parts.push((bracketed, words(part)));
        bracketed = match part.chars().last() {
            Some('(' | '[') => true,
            Some(')' | ']') => false,
            _ => bracketed,
        };
    }
    let found = parts.iter().enumerate().find_map(|(at, (_, part))| {
        part.windows(name.len().max(1)).position(|some| some == name).map(|within| (at, within))
    });
    // (A name with such a dash in it is in no part whole: nothing is known, nothing is held
    // against it.)
    let Some((at, within)) = found else { return Default::default() };
    let straight = parts[at].1[within + name.len()..].to_vec();
    let others = parts[at + 1..].iter().filter(|(bracketed, _)| !bracketed).map(|(_, words)| words.clone());
    (parts[at].1[..within].to_vec(), std::iter::once(straight).chain(others).collect())
}

/// A way to get it that is fetching it oneself, by what the shop calls it.
fn fetched(way: &str) -> bool {
    let low = way.to_lowercase();
    // As shops write it, in the languages of the countries most of them are in.
    const WAYS: &[&str] = &[
        "pickup",
        "pick up", // (not shown)
        "pick-up",
        "ramassage",
        "retrait",
        "abholung",
        "ritiro",
        "recogida",
        "local delivery", // (not shown)
    ];
    WAYS.iter().any(|way| low.contains(way))
}

#[cfg(test)]
mod tests;
