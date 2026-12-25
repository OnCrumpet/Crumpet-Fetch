//! Which games Xbox Game Pass has, by Microsoft's own public lists.
//!
//! * `GET https://catalog.gamepass.com/sigls/v2?id=<list>&language=en-us&market=US`: one
//!   list, as `[{"title": …}, {"id": "9P8LR42PTRGJ"}, …]`. The ids are the Microsoft
//!   Store's. Where Game Pass is not sold the answer is "not found", and where it has no
//!   games in the cloud that list is empty.
//! * `GET https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds=<ids>&market=US&languages=en-us&fieldsTemplate=Details`:
//!   the names, pictures and age ratings of many at once, some 70 KB for each and 14 as it
//!   is sent. ("Browse" is a fifth of that, and says nothing of ages.)
//!
//! Neither needs an account, and Microsoft documents neither for others, so they are read
//! loosely and asked as little as will do. [Read from the live service on 2026-12-24, in
//! ten countries: 611 games for PCs and 564 in the cloud in the United States.]

use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{valid_key, SourceKind};
use crate::parental::{age_of_rating, Rating};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One of Microsoft's lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    /// Every game of PC Game Pass, EA Play's among them.
    Pc,
    /// What came to PC Game Pass lately.
    PcNew,
    /// Every game that Game Pass streams to a browser.
    Cloud,
    /// What came to Game Pass on the Xbox lately, much of it in the cloud too.
    XboxNew,
}

impl List {
    fn id(self) -> &'static str {
        match self {
            List::Pc => "609d944c-d395-4c0a-9ea4-e9f39b52c1ad",
            List::PcNew => "163cdff5-442e-4957-97f5-1050a3546511",
            List::Cloud => "29a81209-df6f-41fd-a528-2ae6b91f719c",
            List::XboxNew => "f13cf6b4-57e6-4459-89df-6aec18cf0538",
        }
    }
}

/// How many games are asked about at once.
const AT_ONCE: usize = 25;

/// A game as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    /// How many people have rated it, on the Xbox and on Windows.
    pub rated: u64,
    /// What every country's board says of it.
    #[serde(default)]
    pub ratings: Vec<Rating>,
}

/// The address of a list in one country.
pub fn address(list: List, country: &str) -> String {
    format!("https://catalog.gamepass.com/sigls/v2?id={}&language=en-us&market={country}", list.id())
}

/// The ids on a list, in Microsoft's order. None where Game Pass is not sold; an error where
/// the list is not found in the United States either, where it is: its number is then
/// another one now, which is nothing to do with the country.
pub fn listed(http: &dyn Http, list: List, country: &str) -> Result<Vec<String>> {
    let text = match http.get(&address(list, country)) {
        Ok(text) => text,
        Err(Error::NotFound(_)) => {
            let moved = country == "US" || matches!(http.get(&address(list, "US")), Err(Error::NotFound(_)));
            return match moved {
                true => Err(Error::Parse("Microsoft's list of games is no longer where it was.".to_string())),
                false => Ok(Vec::new()),
            };
        }
        Err(e) => return Err(e),
    };
    let entries: Vec<Value> = serde_json::from_str(&text)?;
    let ids = entries.iter().filter_map(|entry| entry.get("id")?.as_str());
    Ok(ids.filter(|id| valid_key(SourceKind::MicrosoftStore, id)).map(str::to_string).collect())
}

/// The names and pictures of these, in the order asked for. What is not a game to play
/// by itself (an add-on) is left out, and so is what the service does not know.
pub fn games(http: &dyn Http, ids: &[String], country: &str) -> Result<Vec<Game>> {
    let mut found = Vec::new();
    for some in ids.chunks(AT_ONCE) {
        let url = format!(
            "https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds={}&market={country}&languages=en-us&fieldsTemplate=Details",
            some.join(",")
        );
        let answer: Value = serde_json::from_str(&http.get(&url)?)?;
        let products = answer.get("Products").and_then(Value::as_array).cloned().unwrap_or_default();
        let read: Vec<Game> = products.iter().filter_map(read).collect();
        found.extend(some.iter().filter_map(|id| read.iter().find(|game| game.id == *id)).cloned());
    }
    Ok(found)
}

fn read(product: &Value) -> Option<Game> {
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let id = text(product, "ProductId").to_ascii_uppercase();
    let words = product.get("LocalizedProperties")?.get(0)?;
    let name = text(words, "ProductTitle").trim().to_string();
    if text(product, "ProductKind") != "Game" || name.is_empty() || !valid_key(SourceKind::MicrosoftStore, &id) {
        return None;
    }
    let pictures = words.get("Images").and_then(Value::as_array).cloned().unwrap_or_default();
    // Square ones: a game's box art, else its logo.
    let icon = ["BoxArt", "Logo"].iter().find_map(|kind| {
        let one = pictures.iter().find(|picture| text(picture, "ImagePurpose") == *kind)?;
        let url = format!("https:{}", text(one, "Uri"));
        crate::source::msstore::own_picture(&url).then(|| format!("{url}?w=256&h=256"))
    });
    let market = |key: &str| product.get("MarketProperties")?.get(0)?.get(key)?.as_array();
    let counted = market("UsageData");
    let ever = counted.and_then(|all| all.iter().find(|one| text(one, "AggregateTimeSpan") == "AllTime"));
    let rated = ever.and_then(|one| one.get("RatingCount")?.as_u64()).unwrap_or(0);
    let boards = market("ContentRatings").into_iter().flatten();
    let ratings = boards.filter_map(|one| rating(one.get("RatingId")?.as_str()?)).collect();
    Some(Game { id, name, icon, rated, ratings })
}

/// What a board says, from how Microsoft writes it ("PEGI:16", "ESRB:M", "USK:Everyone"),
/// with the board named as Epic names it, and a refusal to rate it as below nought.
/// [Read from the ratings of 20 games on 2026-12-24; the letters not seen there are the
/// boards' own.]
pub(crate) fn rating(said: &str) -> Option<Rating> {
    let (board, said) = said.split_once(':')?;
    let (board, letters) = match board {
        "ESRB" => ("ESRB", Some(1)),
        "COB-AU" => ("ACB", Some(5)),
        "CERO" => ("CERO", Some(7)),
        "DJCTQ" => ("ClassInd", None),
        "OFLC-NZ" => ("OFLC", None),
        "GRB" => ("GRAC", None),
        "TCA" => ("DGSC", None),
        "GAMR" => ("Gmedia", None),
        "PCBP" => ("Russia", None),
        "IARC" => ("Generic", None),
        own => (own, None),
    };
    // (Australia's 15 and over is "MA" here, and "MA15" elsewhere.)
    let said = said.to_ascii_lowercase();
    let known = letters.and_then(|board| match said.as_str() {
        "ma" => Some(15),
        "r" => Some(18),
        said => age_of_rating(board, said),
    });
    // (The first number: South Africa's "10-12PG" is for ten and over.)
    let digits: String = said.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    let age = known.map(i32::from).or_else(|| digits.parse().ok()).or(match said.as_str() {
        "everyone" | "all" | "a" | "l" | "al" | "g" => Some(0),
        "p" => Some(6),
        "pg" => Some(8),
        "m" => Some(15),
        "r" => Some(18),
        "rc" => Some(-1),
        _ => None,
    })?;
    (-1..=21).contains(&age).then(|| Rating { board: board.to_string(), age })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Microsoft's two services, with invented games.
    pub(crate) struct Xbox {
        /// The countries where Game Pass is, and where it has games in the cloud.
        pub(crate) asked: std::sync::Mutex<Vec<String>>,
        /// Whether what is asked of the games' names stays without an answer.
        pub(crate) silent: std::sync::Mutex<bool>,
    }

    pub(crate) fn xbox() -> std::sync::Arc<Xbox> {
        std::sync::Arc::new(Xbox { asked: Default::default(), silent: Default::default() })
    }

    const GAMES: [(&str, &str, &str, u64); 4] = [
        ("9AAAAAAAAAA1", "Copper Tides", "Game", 12),
        ("9AAAAAAAAAA2", "Night Orchard", "Game", 900),
        ("9AAAAAAAAAA3", "Copper Tides: The Lost Isle", "Durable", 3),
        ("9AAAAAAAAAA4", "Paper Lanterns", "Game", 40),
    ];

    impl Http for Xbox {
        fn get(&self, url: &str) -> Result<String> {
            self.asked.lock().unwrap().push(url.to_string());
            let on = |list: List, country: &str| url == address(list, country);
            let ids = |some: &[usize]| {
                let mut all = vec![serde_json::json!({ "siglId": "a", "title": "All games" })];
                all.extend(some.iter().map(|n| serde_json::json!({ "id": GAMES[*n].0 })));
                Ok(Value::Array(all).to_string())
            };
            if on(List::Cloud, "US") {
                return ids(&[0, 1]);
            }
            if on(List::Cloud, "AE") {
                return ids(&[]);
            }
            if on(List::XboxNew, "US") {
                return ids(&[3, 1]);
            }
            if on(List::Pc, "US") || on(List::PcNew, "US") {
                return ids(&[2, 3, 0]);
            }
            if *self.silent.lock().unwrap() {
                return Err(Error::Network(url.to_string()));
            }
            if let Some(rest) = url.strip_prefix("https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds=") {
                let asked: Vec<&str> = rest.split('&').next().unwrap_or_default().split(',').collect();
                let known = GAMES.iter().rev().filter(|game| asked.contains(&game.0));
                let products: Vec<Value> = known
                    .map(|(id, name, kind, rated)| {
                        serde_json::json!({
                            "ProductId": id, "ProductKind": kind,
                            "LocalizedProperties": [{ "ProductTitle": name, "Images": [
                                { "ImagePurpose": "Poster", "Uri": "//store-images.s-microsoft.com/image/poster" },
                                { "ImagePurpose": "Logo", "Uri": "//elsewhere.example/logo" },
                                { "ImagePurpose": "BoxArt", "Uri": format!("//store-images.s-microsoft.com/image/{id}") },
                            ] }],
                            "MarketProperties": [{ "UsageData": [
                                { "AggregateTimeSpan": "7Days", "RatingCount": 1 },
                                { "AggregateTimeSpan": "AllTime", "RatingCount": rated },
                            ], "ContentRatings": [{ "RatingId": "ESRB:T" }, { "RatingId": "USK:16" }] }],
                        })
                    })
                    .collect();
                return Ok(serde_json::json!({ "Products": products }).to_string());
            }
            Err(Error::NotFound(url.to_string()))
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(Error::Cancelled)
        }
    }

    #[test]
    fn a_list_is_read_in_its_order_and_an_add_on_is_no_game() {
        let web = xbox();
        let ids = listed(&*web, List::Pc, "US").unwrap();
        assert_eq!(ids, ["9AAAAAAAAAA3", "9AAAAAAAAAA4", "9AAAAAAAAAA1"]);
        let found = games(&*web, &ids, "US").unwrap();
        assert_eq!(found.iter().map(|game| game.name.as_str()).collect::<Vec<_>>(), ["Paper Lanterns", "Copper Tides"]);
        assert_eq!(
            found[1].icon.as_deref(),
            Some("https://store-images.s-microsoft.com/image/9AAAAAAAAAA1?w=256&h=256")
        );
        assert_eq!(found[1].rated, 12, "of all time, not of the week");
        let age = |country: &str| crate::parental::age_in(&found[1].ratings, country);
        assert_eq!((age("US"), age("DE")), ((Some(13), false), (Some(16), false)));
    }

    /// As Microsoft wrote them for twenty games on 2026-12-24.
    #[test]
    fn a_boards_word_is_read_as_the_age_it_means() {
        let all = [
            ("ESRB:E10", "ESRB", 10),
            ("ESRB:M", "ESRB", 17),
            ("ESRB:AO", "ESRB", 18),
            ("COB-AU:PG", "ACB", 8),
            ("COB-AU:MA", "ACB", 15),
            ("COB-AU:R", "ACB", 18),
            ("CERO:Z", "CERO", 18),
            ("USK:Everyone", "USK", 0),
            ("USK:12", "USK", 12),
            ("DJCTQ:L", "ClassInd", 0),
            ("GRB:All", "GRAC", 0),
            ("OFLC-NZ:R13", "OFLC", 13),
            ("CSRR:PG12", "CSRR", 12),
            ("TCA:R", "DGSC", 18),
            ("IARC:16", "Generic", 16),
            ("FPB:10-12PG", "FPB", 10),
            ("FPB:A", "FPB", 0),
            ("COB-AU:RC", "ACB", -1),
        ];
        for (said, board, age) in all {
            assert_eq!(rating(said), Some(Rating { board: board.to_string(), age }), "{said}");
        }
        assert_eq!((rating("ESRB:RP"), rating("nothing")), (None, None), "still to be rated");
    }

    struct Nowhere;
    impl Http for Nowhere {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(Error::Cancelled)
        }
    }

    #[test]
    fn a_country_without_game_pass_has_no_games_and_that_is_no_fault() {
        assert!(listed(&*xbox(), List::Cloud, "AE").unwrap().is_empty(), "no cloud there");
        assert!(listed(&*xbox(), List::Cloud, "CN").unwrap().is_empty(), "not sold there");
        // Found nowhere, not even where it is sold: that is not about the country.
        for country in ["US", "CN"] {
            assert!(matches!(listed(&Nowhere, List::Cloud, country), Err(Error::Parse(_))), "{country}");
        }
    }
}
