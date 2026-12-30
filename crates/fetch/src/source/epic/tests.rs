use super::*;
use std::sync::Mutex;

/// Epic's two services, with made-up games.
struct Store {
    games: Vec<Value>,
    gifts: Value,
    /// A key that Epic does not answer for, with all that is asked along with it.
    silent_on: Option<&'static str>,
    asked: Mutex<Vec<Value>>,
}

impl Http for Store {
    fn get(&self, _: &str) -> Result<String> {
        match self.gifts.is_null() {
            true => Err(Error::NotFound("no answer".into())),
            false => Ok(self.gifts.to_string()),
        }
    }
    fn download(&self, _: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
    fn post_json(&self, _: &str, body: &str) -> Result<String> {
        let body: Value = serde_json::from_str(body).unwrap();
        self.asked.lock().unwrap().push(body.clone());
        let query = body["query"].as_str().unwrap();
        if self.silent_on.is_some_and(|key| query.contains(key)) {
            return Err(Error::NotFound("no answer".into()));
        }
        // One answer for each game asked for by its key, else the whole list.
        let mut parts = serde_json::Map::new();
        for (at, part) in query.split("namespace:\"").skip(1).enumerate() {
            let key = part.split('"').next().unwrap();
            let own: Vec<&Value> = self.games.iter().filter(|game| game["namespace"] == key).collect();
            parts.insert(format!("g{at}"), json!({ "elements": own }));
        }
        if parts.is_empty() {
            let elements: Vec<Value> = self.games.iter().cloned().chain([json!({ "title": 7 })]).collect();
            parts.insert("searchStore".into(), json!({ "elements": elements, "paging": { "total": 41 } }));
        }
        Ok(json!({ "data": { "Catalog": parts } }).to_string())
    }
}

const TIDE: &str = "0a1b2c3d4e5f60718293a4b5c6d7e8f9";

fn game(namespace: &str, title: &str, slug: &str, day: &str, prices: (u64, u64), tags: &[(&str, &str, &str)]) -> Value {
    let tags: Vec<Value> =
        tags.iter().map(|(id, name, group)| json!({ "id": id, "name": name, "groupName": group })).collect();
    json!({
        "namespace": namespace, "title": title, "description": "Sail a small boat between large islands.",
        "longDescription": "<!--textBlock-->\n# About\n<!--text-->\nA long voyage.",
        "effectiveDate": day, "releaseDate": day, "developerDisplayName": null, "publisherDisplayName": "Made Up Games",
        "seller": { "name": "Seller" }, "productSlug": null,
        "keyImages": [
            { "type": "featuredMedia", "url": "https://cdn1.epicgames.com/a/shot.jpg" },
            { "type": "OfferImageWide", "url": "https://cdn1.epicgames.com/a/wide.jpg" },
            { "type": "OfferImageTall", "url": "https://elsewhere.example/tall.jpg" },
            { "type": "heroCarouselVideo", "url": "com.epicgames.video.qs://1?cover=x" },
        ],
        "tags": tags, "categories": [{ "path": "attention/in-app-purchases/supported" }],
        "catalogNs": { "mappings": [{ "pageSlug": slug }] },
        "price": {
            "totalPrice": {
                "discountPrice": prices.0, "originalPrice": prices.1, "currencyCode": "USD",
                "currencyInfo": { "decimals": 2 }
            },
            "lineOffers": [{ "appliedRules": [{ "endDate": "2027-01-07T16:00:00.000Z" }] }]
        }
    })
}

fn store() -> Arc<Store> {
    let windows = ("9547", "Windows", "platform");
    let mac = ("10719", "Mac OS", "platform");
    Arc::new(Store {
        games: vec![
            game(
                TIDE,
                "Tidewater",
                "tidewater-1a2b3c",
                "2020-05-14T14:00:00.000Z",
                (1999, 4999),
                &[
                    ("1307", "Open World", "genre"),
                    ("1367", "RPG", "genre"),
                    ("1264", "Co-op", "feature"),
                    ("9549", "Controller Support", "feature"),
                    ("24570", "Holiday Sale", "event"),
                    windows,
                ],
            ),
            game("aa11", "Glasswing 2", "glasswing-2", "2099-01-01T00:00:00.000Z", (19999, 19999), &[windows]),
            game("bb22", "Orchard", "orchard/home", "2021-01-01T00:00:00.000Z", (0, 0), &[mac]),
            game("cc33", "Ember Row", "ember-row", "2021-01-01T00:00:00.000Z", (699, 699), &[windows, mac]),
        ],
        // A gift has a namespace that is not the game's, and one is still to come.
        gifts: json!({ "data": { "Catalog": { "searchStore": { "elements": [
            {
                "title": "Ember Row", "namespace": "ffff", "productSlug": "ember-row", "catalogNs": { "mappings": null },
                "promotions": { "promotionalOffers": [{ "promotionalOffers": [{
                    "startDate": "2020-01-01T16:00:00.000Z", "endDate": "2098-01-01T16:00:00.000Z",
                    "discountSetting": { "discountPercentage": 0 }
                }] }] }
            },
            {
                "title": "Tidewater", "namespace": "ffff", "productSlug": "tidewater-1a2b3c",
                "promotions": { "promotionalOffers": [], "upcomingPromotionalOffers": [{ "promotionalOffers": [{
                    "startDate": "2020-01-01T16:00:00.000Z", "endDate": "2098-01-01T16:00:00.000Z",
                    "discountSetting": { "discountPercentage": 0 }
                }] }] }
            },
            {
                "title": "Glasswing 2", "namespace": "ffff", "productSlug": "glasswing-2",
                "promotions": { "promotionalOffers": [{ "promotionalOffers": [{
                    "startDate": "2020-01-01T16:00:00.000Z", "endDate": "2098-01-01T16:00:00.000Z",
                    "discountSetting": { "discountPercentage": 50 }
                }] }] }
            },
        ] } } } }),
        silent_on: None,
        asked: Mutex::default(),
    })
}

fn epic(store: &Arc<Store>, device: &str) -> Epic {
    Epic::with_apis(
        store.clone(),
        &Platform::preset(device).unwrap(),
        "https://epic.example/graphql",
        "https://epic.example/free",
    )
}

#[test]
fn a_search_finds_what_runs_here_with_what_it_costs_today() {
    let store = store();
    let hits = epic(&store, "linux-x64-arch").search(" tide ", 10).unwrap();
    let names: Vec<&str> = hits.iter().map(|app| app.name.as_str()).collect();
    assert_eq!(
        names,
        ["Tidewater", "Glasswing 2", "Ember Row"],
        "not the one for macOS alone, nor one that cannot be read"
    );
    let tide = &hits[0];
    assert_eq!(tide.id.to_string(), format!("epic:{TIDE}"));
    assert_eq!(AppId::parse(&tide.id.to_string()).as_ref(), Some(&tide.id));
    assert_eq!((tide.price.as_deref(), tide.author.as_str()), (Some("$19.99"), "Made Up Games"));
    assert_eq!(tide.discount, Some(Discount { percent: 60, was: "$49.99".into() }));
    assert_eq!((tide.game_kind, tide.controls.gamepad, tide.cloud_saves), (Some("rpg"), true, false));
    assert_eq!(tide.homepage, "https://store.epicgames.com/en-US/p/tidewater-1a2b3c");
    assert_eq!(
        tide.icon_url.as_deref(),
        Some("https://cdn1.epicgames.com/a/wide.jpg?h=480&quality=medium&resize=1&w=854")
    );
    // One that cannot be bought yet has a price made up to fill the place: not shown.
    assert_eq!((hits[1].price.as_deref(), hits[1].discount.as_ref()), (None, None));
    // One given away today is free, whatever the catalogue says it costs.
    assert_eq!(hits[2].price.as_deref(), Some("Free"));
    assert_eq!(hits[2].discount, Some(Discount { percent: 100, was: "$6.99".into() }));
    // What was not asked for is not sent, not even as nothing.
    let asked = store.asked.lock().unwrap()[0]["variables"].clone();
    assert_eq!(asked, json!({ "country": "US", "count": 10, "start": 0, "order": "relevancy", "keywords": "tide" }));
}

#[test]
fn a_mac_is_offered_what_is_made_for_it() {
    let names: Vec<String> =
        epic(&store(), "macos-arm64").search("any", 10).unwrap().into_iter().map(|app| app.name).collect();
    assert_eq!(names, ["Orchard", "Ember Row"]);
}

#[test]
fn a_games_page_says_what_epic_says_of_it() {
    let store = store();
    let epic = epic(&store, "linux-x64-arch");
    assert_eq!(epic.summary(TIDE).unwrap().warning.as_deref(), Some(ON_LINUX));
    assert_eq!(epic.summary("aa11").unwrap().warning.as_deref(), Some(NOT_SOLD));
    assert!(matches!(epic.summary("dd44"), Err(Error::NotFound(_))));
    assert!(matches!(epic.summary("x\"){evil}"), Err(Error::NotFound(_))), "never put into a question");
    assert_eq!(epic.about(TIDE).unwrap().as_deref(), Some("# About\n\nA long voyage."));
    assert_eq!(epic.tags(TIDE), ["Open World", "RPG", "Co-op", "Controller Support"]);
    assert_eq!(epic.pictures(TIDE).len(), 1);
    let art = epic.page_art(TIDE);
    assert!(art.hero.is_some() && art.poster.is_none(), "a picture from elsewhere is not fetched");
    let standing = epic.standing(TIDE, "en");
    assert!(standing.players.together && !standing.players.alone && standing.inside.purchases);
    assert_eq!((standing.released.as_str(), standing.sale_ends), ("2020-05-14", Some(1_799_337_600)));
    assert_eq!(
        epic.standing("cc33", "en").sale_ends,
        seconds("2098-01-01T16:00:00.000Z"),
        "until when it is given away"
    );
    assert_eq!(epic.standing("aa11", "en").released, "", "not out yet");
}

#[test]
fn a_game_is_handed_over_to_its_page_on_each_system_it_runs_on() {
    let store = store();
    let of = |device: &str, key: &str| {
        let release = epic(&store, device).releases(key).unwrap().remove(0);
        // (Or it would be refused when somebody presses "Get it on Epic".)
        assert!(release.assets.iter().all(|a| crate::plan::store_link_ok(&a.url)));
        release.assets.into_iter().map(|a| (a.info.unwrap().os, a.url)).collect::<Vec<_>>()
    };
    let page = "https://store.epicgames.com/en-US/p/tidewater-1a2b3c".to_string();
    assert_eq!(
        of("linux-x64-arch", TIDE),
        [(TargetOs::Known(Os::Windows), page.clone()), (TargetOs::Known(Os::Linux), page)]
    );
    let page = "https://store.epicgames.com/en-US/p/orchard".to_string();
    assert_eq!(of("linux-x64-arch", "bb22"), [(TargetOs::Known(Os::MacOs), page)], "nothing for Linux in a Mac game");
}

#[test]
fn a_game_the_account_owns_is_downloaded_here_and_has_a_page_after_epic_stops_selling_it() {
    use crate::asset::Format;
    let store = store();
    let owned = |namespace: &str, app: &str, through: &str| EpicGame {
        app: app.into(),
        namespace: namespace.into(),
        title: "A game".into(),
        windows: Some("1.2".into()),
        through: through.into(),
        ..Default::default()
    };
    let games = vec![owned(TIDE, "Tide", ""), owned("cc33", "Fortune", "The EA App"), owned("dead", "Gone", "")];
    let epic = epic(&store, "linux-x64-arch").owned_by(Arc::new(std::sync::RwLock::new(games)));
    let on_linux = |key: &str| {
        let release = epic.releases(key).unwrap().remove(0);
        let here = release.assets.into_iter().filter(|a| a.info.as_ref().unwrap().os == TargetOs::Known(Os::Linux));
        (release.version, here.map(|a| (a.info.unwrap().format, a.url)).collect::<Vec<_>>())
    };
    let (version, assets) = on_linux(TIDE);
    assert_eq!(version, "1.2");
    assert_eq!(assets[0], (Format::EpicGame, "epic-game://Tide/windows".to_string()));
    assert_eq!((assets.len(), assets[1].0), (2, Format::StoreApp));
    let (_, assets) = on_linux("cc33");
    assert_eq!(assets.iter().map(|a| a.0).collect::<Vec<_>>(), [Format::StoreApp], "another launcher installs it");
    assert_eq!(on_linux("dead").1, [(Format::EpicGame, "epic-game://Gone/windows".to_string())]);
    let gone = epic.summary("dead").unwrap();
    assert_eq!((gone.name.as_str(), gone.price), ("A game", None));
    assert!(epic.summary("beef").is_err() && epic.releases("beef").is_err());
}

#[test]
fn what_is_given_away_now_is_listed_as_the_game_it_is() {
    let mut shop = Arc::into_inner(store()).unwrap();
    let windows = ("9547", "Windows", "platform");
    let given = |key: &str, title: &str, usual: u64, tag| {
        let slug = title.to_lowercase().replace(' ', "-");
        game(key, title, &slug, "2021-01-01T00:00:00.000Z", (0, usual), &[tag])
    };
    shop.games.push(given("dd44", "Small Lamp", 199, windows));
    shop.games.push(given("ee55", "Large Lamp", 1999, windows));
    shop.games.push(given("ff66", "Mac Lamp", 2999, ("10719", "Mac OS", "platform")));
    // An add-on given away, whose page is its game's; and a pack for a game that is always free.
    shop.games.push(game("aa77", "Free Harbour", "free-harbour", "2021-01-01T00:00:00.000Z", (0, 0), &[windows]));
    let mut gift = |title: &str, slug: &str, filed: &str| {
        let gifts = shop.gifts["data"]["Catalog"]["searchStore"]["elements"].as_array_mut().unwrap();
        let mut one = gifts[0].clone();
        one["title"] = json!(title);
        one["productSlug"] = json!(slug);
        one["categories"] = json!([{ "path": filed }]);
        gifts.push(one);
    };
    gift("Tidewater: More Maps", "tidewater-1a2b3c", "addons/durable");
    gift("Harbour Pack", "free-harbour", "games");
    let shop = Arc::new(shop);
    let said = |given: Vec<Giveaway>| -> Vec<(String, Option<u64>)> {
        given.into_iter().map(|one| (one.app.id.key, one.until)).collect()
    };
    let (catalogues, gifts) = (Some(1_799_337_600), Some(4_039_430_400));
    // Epic's own first, by the game's number and not the gift's, until the gift ends; then the
    // makers', dearest first. Not the gift still to come, a game that never cost anything, one
    // that is only cheaper, or one that does not run here.
    let here = epic(&shop, "linux-x64-arch");
    let all = [("cc33".to_string(), gifts), ("ee55".to_string(), catalogues), ("dd44".to_string(), catalogues)];
    assert_eq!(said(here.giveaways(10)), all);
    assert_eq!(said(here.giveaways(1)), all[..1]);
    let first = here.giveaways(1).remove(0).app;
    assert_eq!(first.price.as_deref(), Some("Free"));
    assert_eq!(first.discount, Some(Discount { percent: 100, was: "$6.99".to_string() }));
    let asked = shop.asked.lock().unwrap().iter().any(|body| {
        let asked = &body["variables"];
        asked["sale"] == true
            && asked["nothing"] == true
            && body["query"].as_str().unwrap().contains("freeGame:$nothing")
    });
    assert!(asked, "the catalogue was asked for them all");
    // What the account has already is not offered to it again.
    let own =
        EpicGame { app: "Lamp".into(), namespace: "ee55".into(), title: "Large Lamp".into(), ..Default::default() };
    let here = epic(&shop, "linux-x64-arch").owned_by(Arc::new(std::sync::RwLock::new(vec![own])));
    assert_eq!(said(here.giveaways(10)), [all[0].clone(), all[2].clone()]);
}

#[test]
fn prices_are_asked_for_many_at_once() {
    let store = store();
    let keys: Vec<String> = [TIDE, "aa11", "nothing", "cc33", "NOT A KEY"].map(String::from).to_vec();
    let prices = epic(&store, "linux-x64-arch").prices(&keys);
    let said: Vec<(&str, Option<&str>)> =
        prices.iter().map(|(key, price, _)| (key.as_str(), price.as_deref())).collect();
    assert_eq!(said, [(TIDE, Some("$19.99")), ("aa11", None), ("cc33", Some("Free"))]);
    assert_eq!(store.asked.lock().unwrap().len(), 1);
}

#[test]
fn what_epic_does_not_answer_for_is_no_price() {
    // The gifts: a game given away would be told of at its full price.
    let mut quiet = Arc::into_inner(store()).unwrap();
    quiet.gifts = Value::Null;
    assert!(epic(&Arc::new(quiet), "linux-x64-arch").prices(&["cc33".to_string()]).is_empty());
    // One question of several: what the others were answered stands.
    let mut some = Arc::into_inner(store()).unwrap();
    some.silent_on = Some("0f0f");
    let mut keys = vec![TIDE.to_string()];
    keys.extend((0..AT_ONCE).map(|n| format!("0f0f{n}")));
    keys.push("cc33".into());
    keys.insert(1, "aa11".into());
    keys.extend((0..AT_ONCE).map(|n| format!("ee{n}")));
    let mut far = keys.split_off(2);
    far.retain(|key| key != "cc33");
    // (Two groups: the first with the silent one in it, the second without.)
    let mut asked: Vec<String> = far.iter().take(AT_ONCE).cloned().collect();
    asked.extend(keys);
    let prices = epic(&Arc::new(some), "linux-x64-arch").prices(&asked);
    assert_eq!(prices.iter().map(|(key, ..)| key.as_str()).collect::<Vec<_>>(), [TIDE, "aa11"]);
}

#[test]
fn a_page_with_several_downloads_offers_the_game_and_says_so() {
    let store = store();
    let owned = |app: &str, title: &str, version: &str| EpicGame {
        app: app.into(),
        namespace: TIDE.into(),
        title: title.into(),
        windows: Some(version.into()),
        ..Default::default()
    };
    let games = vec![owned("Alpha", "Tidewater Test Server", "0.9"), owned("Tide", "Tidewater®", "1.2")];
    let epic = epic(&store, "linux-x64-arch").owned_by(Arc::new(std::sync::RwLock::new(games)));
    let release = epic.releases(TIDE).unwrap().remove(0);
    let own: Vec<&str> = release.assets.iter().map(|a| a.url.as_str()).filter(|url| url.starts_with("epic-")).collect();
    assert_eq!((release.version.as_str(), own), ("1.2", vec!["epic-game://Tide/windows"]));
    assert_eq!(epic.summary(TIDE).unwrap().warning.as_deref(), Some(SEVERAL));
}

#[test]
fn only_epics_own_pictures_are_shown() {
    assert!(own_picture("https://cdn1.epicgames.com/a.jpg").is_some());
    for odd in [
        "https://evil.example#.epicgames.com/a",
        "https://evil.example\\.epicgames.com/a",
        "https://a@b.epicgames.com/a",
        "http://cdn1.epicgames.com/a",
    ] {
        assert_eq!(own_picture(odd), None, "{odd}");
    }
}

#[test]
fn a_list_goes_on_until_epic_has_no_more() {
    let store = store();
    let epic = epic(&store, "linux-x64-arch");
    assert!(
        !epic.shelf("rpg", 1).unwrap().unwrap().1 && epic.shelf("rpg", 2).unwrap().unwrap().1,
        "41 games, 40 a page"
    );
    assert!(epic.shelf("no such list", 1).unwrap().is_none());
    let asked = store.asked.lock().unwrap();
    assert_eq!((&asked[1]["variables"]["start"], &asked[1]["variables"]["tag"]), (&json!(40), &json!("1367")));
    assert!(asked[1]["variables"]["until"].as_str().unwrap().starts_with("[,20"), "only what is out");
}

#[test]
fn a_question_epic_refuses_is_a_failure_and_not_an_empty_shop() {
    struct Refusing;
    impl Http for Refusing {
        fn get(&self, _: &str) -> Result<String> {
            Err(Error::Network("no".into()))
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            unreachable!()
        }
        fn post_json(&self, _: &str, _: &str) -> Result<String> {
            Ok(r#"{"errors":[{"message":"no"}],"data":{"Catalog":{"searchStore":null}}}"#.into())
        }
    }
    let epic = Epic::new(Arc::new(Refusing), &Platform::preset("linux-x64-arch").unwrap());
    assert!(epic.search("tide", 5).is_err() && epic.shelf("new", 1).is_err());
    assert!(epic.collections(5).is_empty());
}

#[test]
fn money_without_cents_is_not_a_hundred_times_too_little() {
    let total = |amount: u64, currency: &str, decimals: u32| Total {
        discount_price: amount,
        original_price: amount,
        currency_code: currency.into(),
        currency_info: Some(Currency { decimals: Some(decimals) }),
    };
    assert_eq!(total(3280, "JPY", 0).said(3280), "3280.00 JPY");
    assert_eq!(total(1699, "CAD", 2).said(1699), "$16.99");
}

#[test]
fn a_tiles_picture_is_there_larger_for_a_page() {
    let tile = sized("https://cdn1.epicgames.com/a/wide.jpg", 854, 480);
    let large = "https://cdn1.epicgames.com/a/wide.jpg?h=720&quality=medium&resize=1&w=1280";
    assert_eq!(larger(&tile).as_deref(), Some(large));
    assert_eq!(larger(large), None, "once");
}

#[test]
fn the_demos_epic_answers_as_the_real_one_does() {
    let platform = Platform::preset("linux-x64-arch").unwrap();
    let epic = Epic::new(Arc::new(crate::demo::DemoHttp), &platform);
    let found = epic.search("marsh", 10).unwrap();
    assert_eq!((found.len(), found[0].price.as_deref()), (1, Some("$12.99")));
    let given: Vec<String> = epic.giveaways(10).into_iter().map(|one| one.app.name).collect();
    assert_eq!(given, ["The Clockmaker's Stair", "Paper Lanterns"]);
    assert_eq!(epic.summary(&found[0].id.key).unwrap().name, "Saltmarsh Couriers");
}

/// A game is for the age the board of the person's country says. The boards and their ages
/// are as Epic gave them for "Control" and others on 2026-12-24.
#[test]
fn a_game_is_rated_as_the_persons_own_country_rates_it() {
    let rated = |ratings: Value, country: &str| {
        let mut offer = game("aa11", "Glasswing", "glasswing", "2021-01-01T00:00:00.000Z", (999, 999), &[]);
        offer["catalogNs"]["ageGatings"] = ratings;
        let offer: Offer = serde_json::from_value(offer).unwrap();
        let app = offer.summary(now_unix(), &[], country).unwrap();
        (app.min_age, app.adult)
    };
    let board = |name: &str, age: i32| json!({ "ratingSystem": name, "ageControl": age });
    let many = json!([board("PEGI", 16), board("GRAC", 19), board("USK", 12), board("ESRB", 17)]);
    for (country, age) in [("US", 17), ("DE", 12), ("FR", 16), ("KR", 18)] {
        assert_eq!(rated(many.clone(), country), (Some(age), false), "{country}");
    }
    assert_eq!(rated(many, "AU"), (Some(18), false), "not rated there: the strictest that did");
    let general = json!([board("Russia", 16), board("Generic", 7)]);
    assert_eq!(rated(general, "IN"), (Some(7), false), "the rating for countries without a board");
    let without_its_own = json!([board("Generic", 12), board("PEGI", 18)]);
    assert_eq!(rated(without_its_own, "DE"), (Some(18), false), "a country with a board of its own");
    // Refused is not "for everyone", and another country's refusal is no rating.
    let refused = json!([board("GRAC", -1), board("ESRB", 0)]);
    assert_eq!(rated(refused.clone(), "KR"), (Some(18), false));
    assert_eq!(rated(refused, "FR"), (Some(0), false));
    // The ESRB alone tells adults only from mature.
    assert_eq!(rated(json!([board("ESRB", 18), board("PEGI", 18)]), "FR"), (Some(18), true));
    assert_eq!(rated(json!([{ "ratingSystem": "ESRB", "ageControl": 17.0 }]), "US"), (Some(17), false));
    assert_eq!(
        rated(json!([{ "ratingSystem": "ESRB", "ageControl": "17" }, board("PEGI", 12)]), "US"),
        (Some(17), false)
    );
    // None at all, or not said of a board that was asked.
    for none in [json!([]), Value::Null, json!([{ "ratingSystem": "ACB", "ageControl": null }, null, 7])] {
        assert_eq!(rated(none, "US"), (None, false));
    }
}

#[test]
fn epics_ratings_are_asked_for() {
    let store = store();
    epic(&store, "linux-x64-arch").search("tide", 5).unwrap();
    let asked = store.asked.lock().unwrap();
    assert!(asked[0]["query"].as_str().unwrap().contains("ageGatings{ratingSystem ageControl}"));
}
