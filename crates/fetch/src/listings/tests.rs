//! The shops, the prices and the titles here are made up: what a catalog answers may be
//! kept for a day at most, and a repository keeps things for good.

use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

fn game(title: &str) -> Wanted {
    Wanted { kind: Kind::Game, title: title.to_string(), by: String::new(), year: None, country: "CA".to_string() }
}

fn film(title: &str) -> Wanted {
    Wanted { kind: Kind::Film, ..game(title) }
}

fn album(title: &str, by: &str) -> Wanted {
    Wanted { kind: Kind::Album, by: by.to_string(), ..game(title) }
}

fn one(title: &str, amount: u64) -> Value {
    json!({"title": title, "seller": "Example Games", "price": {"amount": amount, "currency": "CAD"},
        "condition": "new", "link": format!("https://shop.example.com/{amount}?_gsid=Ab%2B1&utm_source=x"),
        "picture": "https://cdn.example.com/a.png", "from": "Shopify"})
}

fn with(mut listing: Value, key: &str, value: Value) -> Value {
    listing[key] = value;
    listing
}

fn sorted(all: Vec<Value>, wanted: &Wanted) -> Vec<Listing> {
    read(&json!({ "listings": all }).to_string(), wanted).unwrap()
}

/// Is a listing of this title kept?
fn kept(title: &str, wanted: &Wanted) -> bool {
    !sorted(vec![one(title, 4000)], wanted).is_empty()
}

#[test]
fn a_listing_is_read_with_everything_its_shop_says() {
    let mut given = one("Example Quest™ - Nintendo Switch", 4499);
    given["usual"] = json!({"amount": 5999, "currency": "CAD"});
    given["condition"] = json!("used");
    given["shipping"] = json!([
        {"name": "Express", "amount": 1500, "currency": "CAD"},
        {"name": "Store pickup", "amount": 100, "currency": "CAD"},
        {"name": "Standard", "amount": 599, "currency": "CAD"},
        {"name": "Local", "amount": 0, "currency": "CAD"},
        {"name": "Abroad", "amount": 1, "currency": "USD"},
    ]);
    let all = sorted(vec![given], &game("Example Quest"));
    let cad = |hundredths| Money { hundredths, currency: "CAD".to_string() };
    assert_eq!(
        all,
        [Listing {
            title: "Example Quest™ - Nintendo Switch".to_string(),
            seller: "Example Games".to_string(),
            price: cad(4499),
            usual: Some((cad(5999), 25)),
            shipping: Some(cad(599)),
            condition: Condition::Used,
            format: "Nintendo Switch",
            // (Untouched: it says which app sent the person.)
            link: "https://shop.example.com/4499?_gsid=Ab%2B1&utm_source=x".to_string(),
            picture: "https://cdn.example.com/a.png".to_string(),
            from: "Shopify".to_string(),
        }]
    );
}

#[test]
fn what_cannot_be_held_is_left_out() {
    let wanted = game("Example Quest 3");
    for held in [
        "Example Quest 3 (Xbox Series X)",
        "EXAMPLE QUEST III PS5",
        "Example Quest 3",
        "Example Quest 3 (Pre-owned)",
        "Example Quest 3 Deluxe Edition Xbox with Stickers & Soundtrack",
        "PS4 Example Quest 3 (Japanese Cover)",
        "Example Quest 3 (PC, Big Box)",
    ] {
        assert!(kept(held, &wanted), "{held}");
    }
    for not in [
        "Example Quest 3 (Xbox Series X/S) - Xbox Live Key EUROPE",
        "Example Quest 3 (Xbox Series X|S) - Digital Code",
        "Example Quest 3 PC Steam",
        "Example Quest 3 - PC",
        "Example Quest 3 PS5 account",
        "Example Quest 3 - Digital Deluxe Edition PS5",
        "Example Quest 3 Download PS5",
    ] {
        assert!(!kept(not, &wanted), "{not}");
    }
    let from = |seller: &str| {
        !sorted(vec![with(one("Example Quest 3 PS5", 4000), "seller", json!(seller))], &wanted).is_empty()
    };
    assert!(from("Keystone Games") && !from("24EXAMPLEKEYS") && !from("Juegos Digitales Ejemplo"));
    let sent = json!([{"name": "Post", "amount": 900, "currency": "CAD"}]);
    assert!(!sorted(vec![with(one("Example Quest 3 - PC", 4000), "shipping", sent)], &wanted).is_empty());
    // A film's disc comes with a code too, a record with a card.
    let film = film("Example Night");
    assert!(kept("Example Night [Includes Digital Copy] [4K Ultra HD Blu-ray]", &film));
    assert!(!kept("Example Night Digital Code", &film));
    assert!(kept("Example Songs LP + download card", &album("Example Songs", "")));
    assert!(!kept("Example Songs (MP3)", &album("Example Songs", "")));
}

#[test]
fn another_thing_of_the_same_name_is_left_out() {
    let wanted = game("Example Quest");
    for not in [
        "Example Quest II - PS5",
        "Example Quest 2 PS5",
        "Example Quest Nightfall Switch 2",
        "Example Quest: Nightfall (PS5)",
        "Example Quest The Board Game",
        "Example Quest Plush",
        "Example Quest PS5 case only",
        "Example Quest PS5 Controller Skin",
        "Example Quest Soundtrack Vinyl",
        "Example Quest scented candle",
        "Example Quest - Nightfall - PS5",
        "Example Quest - Nightfall (Nintendo Switch)",
        "Example Quest - Nightfall PS5",
        "Example Quest - PS5 - Nightfall",
        "Example Quest (PS5) Nightfall",
        "Example Quest | Nightfall | PS5",
        "Example Quest, Nightfall PS5",
        "Example Quest - The Nightfall Series - PS4",
        "Example Quest Nightfall Standard Edition - PlayStation 4",
        "Example Quest Nightfall Édition Standard PS4",
        "Example Quest Nightfall Edition Standard PS4",
        "Example Quest Nightfall Edición Limitada PS5",
        "Example Quest Nightfall PAL Version PS4",
        "Example Quest X/X-2 HD Remaster - PlayStation 4",
        "Example Quest Nightfall Seekers Edition - PS5",
        "Example Quest Nightfall Asia Version PS4",
        "Example Quest: Anniversary - PlayStation 2",
        "Example Quest Collection - PlayStation 3",
        "Example Quest Super PS4",
        "Example Quest Run PS4",
        "New Example Quest - PlayStation 5",
        "New Example Quest: Deluxe Edition - PS5",
        "Example Quest Master PS4",
        "Example Quest Double PS4",
        "Example Quest Open PS4",
        "Example Quest - Edición Nightfall Seekers - PS5",
        "[New Example Quest] Nintendo Switch",
        "Nintendo Switch \"New Example Quest\"",
        "NEW EXAMPLE QUEST PS4",
        "Only Example Quest PS4",
        "Example Quest 2中文版 - Nintendo Switch",
        "Example Quest II中文版 - Nintendo Switch",
        "Example Quest ナイトフォール通常版 PS5",
        "Example Quest PS5 体験版",
        "Example Quest 2版 PS5",
        "Example Quest PC版",
        "Example Quest PC中文版",
        "Super Example Quest PS4",
        "Ultra Example Quest PS4",
        "Beyond Example Quest PS5",
        "Sons of Example Quest - PS5",
        // (Made of it, on a console or with one's name.)
        "Example Quest PS5 - Controller Skin",
        "Example Quest (PS5) Case Only",
        "Example Quest (PS5) Plush",
        "Example Quest (Candle)",
        "Quest Example PS5",
        "Another Game PS5",
    ] {
        assert!(!kept(not, &wanted), "{not}");
    }
    assert!(kept("Example Quest 2 PS5", &game("Example Quest 2")));
    for held in [
        "PS5 Example Quest",
        "New! The Example Quest (Sony PlayStation 5)",
        "Example Games - Example Quest - PS5",
        "Example Quest - Launch Edition - PS5",
        "Example Quest (Multi-Language) - PS5",
        "Example Quest [With Extras] - PS5",
        "Example Quest [With Extras] (Sony PlayStation 4 PS4, 2020)",
        "Example Quest Deluxe Edition for Xbox Series X, Stickers",
        "Jeu PS5 Example Quest",
        "Juego Example Quest PS5",
        "Example Quest - Englisch - PS5",
        "Example Quest - Edición Estándar - PS5",
        "Factory Sealed Example Quest PS5",
        "Special Edition Example Quest PS5",
        "Example Quest - Edición Nightfall - PS5",
        "Example Quest Day One Edition PS5",
        "Example Quest Game of the Year Edition PS4",
        "Example Quest - PlayStation Hits - PlayStation 4",
        "Example Quest - Xbox 360 Platinum Hits",
        "Example Quest - PlayStation 4 - Free Shipping",
        "Example Quest - Pre-Owned - Good Condition - PS4",
        "Example Quest - Nintendo Switch OLED",
        "Example Quest PS4 d'occasion",
        "Example Quest 20th Anniversary Edition PS4",
        "Brand New Example Quest PS5",
        "NEW Example Quest PS5",
        "Example Quest PS4 Same Day Shipping",
        "Example Quest PS4 Japan Import",
        "Example Quest PS4 Loose",
        "Example Quest - PS4 - Rated 12 - UK Seller",
        "Example Quest PS4 Open Box",
        "Example Quest 中文版 PS5",
        "Example Quest PS5版",
        "Example Quest PS5中文版",
        "Example Quest Nintendo Switch版",
        "Example Quest PS5 標準版",
        "Platinum Hits Example Quest Xbox 360",
        "Nintendo Selects: Example Quest - Wii",
        "Example Quest - Limited Run #23 - PS4",
        "Example Quest - PS4 - Fast Shipping - In Stock",
        "Example Quest PS5 Asia English",
        "Example Quest PS4 Disc Only",
        "Example Quest - 通常版 - Nintendo Switch",
        "Example Quest - デラックスエディション - Nintendo Switch",
    ] {
        assert!(kept(held, &wanted), "{held}");
    }
    // (A year after the name, and a console's number, are no sequel.)
    assert!(kept("Example Night 1963 Blu-ray", &film("Example Night")));
    assert!(kept("Example Quest Switch 2 Edition", &wanted));
    assert!(kept("Example Night: Part 2 (4K)", &film("Example Night: Part Two")));
    // The film's next part, in the shop's own language too; an edition with a name of its own.
    for not in
        ["Example Night Part Two 4K", "EXAMPLE NIGHT: PARTE DUE (4K Ultra HD + Blu-ray)", "Example Night - Part 2 DVD"]
    {
        assert!(!kept(not, &film("Example Night")), "{not}");
    }
    assert!(kept("Example Quest: Nightfall Edition - PS5", &wanted));
    // (A name all in capitals does not tell a shop's "NEW" from one of its own.)
    assert!(kept("NEW EXAMPLE 24 PS5", &game("EXAMPLE 24")));
    for not in [
        "Red Example Night 4K Ultra-HD",
        "Only Example Night Blu-ray",
        "Run Example Night Run Blu-ray",
        "Open Example Night (Blu-ray)",
        "The Example Night Run (Blu-ray)",
    ] {
        assert!(!kept(not, &film("Example Night")), "{not}");
    }
    // (A box of films has them all in it, and names no other.)
    for held in
        ["Example Night Collection Blu-ray", "Example Night - 4K - Fast Shipping", "Example Night 4K Japan Import"]
    {
        assert!(kept(held, &film("Example Night")), "{held}");
    }
    // A dash within the name is part of it.
    let dashed = game("Example-Hero");
    assert!(kept("Example-hero - Sony PlayStation 2 (PS2)", &dashed) && kept("PS5-Example Hero", &dashed));
    assert!(!kept("Example-Hero: Another Hero - PlayStation 4", &dashed));
    assert!(!kept("Example-Hero - Nightfall - PS5", &dashed));
    // An album is told by who made it, where the shop says.
    let wanted = album("Blue Example", "Test Player");
    assert!(kept("Test Player - Blue Example (180g LP)", &wanted));
    assert!(kept("Blue Example 2 CD", &wanted));
    assert!(!kept("Somebody Else - Blue Example (Vinyl)", &wanted));
}

#[test]
fn an_edition_only_sold_digitally_is_looked_for_by_the_games_own_name() {
    assert!(kept("Example Quest - PS5", &game("Example Quest: Complete Edition")));
    assert!(kept("Example Quest - PS5", &game("Example Quest - Game of the Year Edition")));
    assert_eq!(question(&game("Example Quest: Complete Edition")), "Example Quest video game");
    assert_eq!(plain_title("Some Edition"), "Some Edition");
}

#[test]
fn what_it_is_on_is_read_from_the_title() {
    for (title, format) in [
        ("Example Quest - Nintendo Switch 2 Edition - Nintendo Switch 2", "Nintendo Switch 2"),
        ("Example Quest – Switch", "Nintendo Switch"),
        ("Example Quest – PlayStation 5 (PS5) Game", "PlayStation 5"),
        ("Example Quest (Xbox Series X/S)", "Xbox Series X|S"),
        ("Example Quest - Xbox One", "Xbox One"),
        ("Example Quest: Deluxe Edition - PC", "PC"),
        ("Example Quest", ""),
    ] {
        assert_eq!(format_of(Kind::Game, title), format, "{title}");
    }
    // Each console as shops write it, and none of them is taken for another game's name.
    for (console, format) in [
        ("Nintendo Switch 2", "Nintendo Switch 2"),
        ("Switch2", "Nintendo Switch 2"),
        ("NSW", "Nintendo Switch"),
        ("Sony PlayStation5", "PlayStation 5"),
        ("PS 4", "PlayStation 4"),
        ("PlayStation 3", "PlayStation 3"),
        ("Sony PlayStation 2", "PlayStation 2"),
        ("PlayStation Vita", "PlayStation Vita"),
        ("PS Vita", "PlayStation Vita"),
        ("Sony PSP", "PSP"),
        ("Xbox360", "Xbox 360"),
        ("Microsoft Xbox Series X|S", "Xbox Series X|S"),
        ("Xbox One", "Xbox One"),
        ("Original Xbox", "Xbox"),
        ("Nintendo Wii U", "Wii U"),
        ("Nintendo Wii", "Wii"),
        ("Nintendo 3DS", "Nintendo 3DS"),
    ] {
        for title in [format!("Example Quest - {console}"), format!("{console} Example Quest")] {
            let found = sorted(vec![one(&title, 4000)], &game("Example Quest"));
            assert_eq!(found.first().map(|found| found.format), Some(format), "{title}");
        }
    }
    for (title, format) in [
        ("Example Night (4K Ultra HD + Blu-ray)", "4K Ultra HD"),
        ("Example Night [BluRay]", "Blu-ray"),
        ("Example Night DVD", "DVD"),
    ] {
        assert_eq!(format_of(Kind::Film, title), format, "{title}");
    }
    for (title, format) in [
        ("Example Songs (180g) LP", "Vinyl"),
        ("Example Songs 2LP", "Vinyl"),
        ("Example Songs (4CD Deluxe)", "CD"),
        ("Example Songs help", ""),
    ] {
        assert_eq!(format_of(Kind::Album, title), format, "{title}");
    }
}

#[test]
fn money_near_the_person_comes_first_and_far_money_not_at_all() {
    let priced = |title: &str, amount: u64, currency: &str| {
        with(one(title, amount), "price", json!({"amount": amount, "currency": currency}))
    };
    let all = sorted(
        vec![
            priced("Example Quest Nightfall Edition - PS5", 1000, "CAD"),
            priced("Example Quest PS5", 2000, "USD"),
            priced("Example Quest", 3000, "CAD"),
            priced("Example Quest PS5", 15900, "KWD"),
            with(
                priced("Example Quest PS4", 5000, "CAD"),
                "shipping",
                json!([{"name": "Post", "amount": 4000, "currency": "CAD"}]),
            ),
            priced("Example Quest Switch", 6000, "CAD"),
            priced("Example Quest Switch", 0, "CAD"),
            priced("Example Quest Switch", 6000, "CAD"),
        ],
        &game("Example Quest"),
    );
    let order: Vec<(&str, u64)> = all.iter().map(|one| (one.title.as_str(), one.price.hundredths)).collect();
    // (With what sending it costs, the one at 50 is dearer than the one at 60.)
    assert_eq!(
        order,
        [
            ("Example Quest Switch", 6000),
            ("Example Quest PS4", 5000),
            ("Example Quest Nightfall Edition - PS5", 1000),
            ("Example Quest PS5", 2000),
            ("Example Quest", 3000),
        ]
    );
    // All for one console stand together, where the first of them would.
    let all = sorted(
        vec![one("Example Quest PS5", 3000), one("Example Quest Switch", 2000), one("Example Quest PS5", 1000)],
        &game("Example Quest"),
    );
    let order: Vec<u64> = all.iter().map(|one| one.price.hundredths).collect();
    assert_eq!(order, [1000, 3000, 2000]);
}

#[test]
fn only_games_that_are_sold_are_looked_for() {
    let app = |id: &str| AppSummary::new(crate::model::AppId::parse(id).unwrap(), "Example Quest");
    let wanted = |app: &AppSummary| Wanted::of(app, "CA");
    assert_eq!(wanted(&app("steam:620")), Some(game("Example Quest")));
    assert_eq!(wanted(&app("github:example/quest")), None);
    let store = app("msstore:9NBLGGH4NNS1");
    assert_eq!(wanted(&store), None);
    assert!(wanted(&AppSummary { game_kind: Some("puzzle"), ..store }).is_some());
    assert_eq!(wanted(&AppSummary { adult: true, ..app("steam:620") }), None);
    assert_eq!(wanted(&AppSummary { restricted: true, ..app("steam:620") }), None);
    assert_eq!(wanted(&AppSummary { name: "—".to_string(), ..app("steam:620") }), None);
}

#[test]
fn amounts_are_in_each_currencys_own_smallest_unit() {
    let of = |amount: u64, currency: &str| {
        money(&Amount { amount, currency: currency.to_string() }).map(|money| (money.hundredths, money.currency))
    };
    assert_eq!(of(4499, "cad"), Some((4499, "CAD".to_string())));
    assert_eq!(of(11276, "JPY"), Some((1_127_600, "JPY".to_string())));
    assert_eq!(of(15900, "KWD"), Some((1590, "KWD".to_string())));
    assert_eq!(of(u64::MAX, "JPY"), None);
    assert_eq!(of(1, "dollars"), None);
}

#[test]
fn another_countrys_dollars_are_not_taken_for_ones_own() {
    let said = |hundredths: u64, currency: &str, country: &str| {
        price(&Money { hundredths, currency: currency.to_string() }, country)
    };
    assert_eq!(said(4499, "CAD", "CA"), "$44.99");
    assert_eq!(said(4499, "USD", "CA"), "44.99 USD");
    assert_eq!(said(4499, "USD", "us"), "$44.99");
    assert_eq!(said(4499, "EUR", "DE"), "€44.99");
    assert_eq!(said(1_127_600, "JPY", "JP"), "11276 JPY");
    assert_eq!(said(4499, "MXN", "MX"), "44.99 MXN");
}

#[test]
fn a_usual_price_that_makes_no_sense_is_no_sale() {
    let off = |usual: u64, currency: &str| {
        let given = with(one("Example Quest PS5", 6999), "usual", json!({"amount": usual, "currency": currency}));
        sorted(vec![given], &game("Example Quest"))[0].usual.clone().map(|(_, off)| off)
    };
    assert_eq!(off(8999, "CAD"), Some(22));
    assert_eq!(off(2_274_650, "CAD"), None);
    assert_eq!(off(6999, "CAD"), None);
    assert_eq!(off(5000, "CAD"), None);
    assert_eq!(off(0, "CAD"), None);
    assert_eq!(off(8999, "USD"), None);
}

#[test]
fn one_listing_that_makes_no_sense_takes_no_other_with_it() {
    let all = sorted(
        vec![
            json!({"title": 4}),
            json!(null),
            with(one("Example Quest PS5", 1), "price", json!({"amount": -5, "currency": "CAD"})),
            with(one("Example Quest PS5", 2), "link", json!("http://shop.example.com/")),
            with(one("Example Quest PS5", 3), "link", json!("javascript:alert(1)")),
            with(one("Example\u{202e} Quest\n𝙋𝙎𝟱 PS5", 4), "picture", json!("file:///etc/passwd")),
        ],
        &game("Example Quest"),
    );
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].title.as_str(), all[0].picture.as_str()), ("Example Quest PS5 PS5", ""));
    assert!(read("<html>", &game("Example Quest")).is_err());
    assert!(read("{}", &game("Example Quest")).is_err());
}

/// A server that counts how often it is asked, and what.
struct Counting {
    asked: AtomicUsize,
    code: u16,
    last: Mutex<String>,
}

impl Http for Counting {
    fn get(&self, _: &str) -> Result<String> {
        panic!("the ordinary cache writes to the disk")
    }
    fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, max: u64) -> Result<Vec<u8>> {
        assert!(fits(url) && max <= 4 << 20);
        for elsewhere in
            ["https://one.example.com.evil.example/v1/listings", "http://192.168.1.1/", "https://b.example"]
        {
            assert!(!fits(elsewhere), "{elsewhere}");
        }
        self.asked.fetch_add(1, Ordering::SeqCst);
        *self.last.lock().unwrap() = url.to_string();
        match self.code {
            200 => Ok(json!({"listings": [one("Counted Quest PS5", 4000)]}).to_string().into_bytes()),
            // (A page to sign in to a network, say.)
            0 => Ok(b"<html>".to_vec()),
            code => Err(Error::Status { code, url: url.to_string() }),
        }
    }
    fn download(&self, _: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

#[test]
fn going_back_to_a_page_asks_nothing_again() {
    let http = Counting { asked: AtomicUsize::new(0), code: 200, last: Mutex::default() };
    let now = Asked::now();
    let later = |by: Duration| Asked { steady: now.steady + by, ..now };
    let at = |by: Duration| find_at(&http, "https://one.example.com", &game("Counted Quest"), later(by)).unwrap();
    for later in [Duration::ZERO, KEPT / 2, KEPT - Duration::from_secs(1)] {
        let found = at(later);
        assert_eq!(found.listings.len(), 1);
        assert_eq!(found.asked, now, "from when the shops were asked, not from now");
    }
    assert_eq!(http.asked.load(Ordering::SeqCst), 1);
    assert_eq!(
        *http.last.lock().unwrap(),
        "https://one.example.com/v1/listings?q=Counted%20Quest%20video%20game&country=CA&currency=CAD"
    );
    find(&http, "https://one.example.com", &Wanted { country: "de".to_string(), ..game("Counted Quest") }).unwrap();
    assert!(http.last.lock().unwrap().ends_with("&country=DE&currency=EUR"));
    // And no longer than a price may be kept.
    let asked = http.asked.load(Ordering::SeqCst);
    assert_eq!(at(KEPT).asked, later(KEPT));
    assert_eq!(http.asked.load(Ordering::SeqCst), asked + 1);
}

#[test]
fn an_answer_that_is_none_is_not_remembered() {
    let answering = |code| {
        let http = Counting { asked: AtomicUsize::new(0), code, last: Mutex::default() };
        find(&http, "https://one.example.com", &game("Counted Quest Garbled"))
            .map(|_| ())
            .map_err(|e| Box::new(e.told("")))
    };
    let told = answering(0).unwrap_err();
    assert_eq!((told.summary.as_str(), told.action), ("This server gives no listings.", Action::TryAgain));
    assert!(answering(200).is_ok());
}

/// A device that slept did not count the time; its clock did. One that is set back says
/// nothing of the time that passed.
#[test]
fn a_price_is_old_after_a_nights_sleep() {
    assert!(Asked::now().left() > KEPT - Duration::from_secs(60));
    assert!(Asked::before(Duration::from_secs(8 * 3600)).left().is_zero());
    let now = Asked::now();
    let awake = Asked { steady: now.steady + KEPT, clock: now.clock - Duration::from_secs(3600) };
    assert!(now.left_at(awake).is_zero());
    let asleep = Asked { clock: now.clock + KEPT, ..now };
    assert!(now.left_at(asleep).is_zero());
}

/// Everything a picture's address may lead to is looked at before it is asked.
#[test]
fn a_picture_comes_from_a_website_and_nowhere_else() {
    struct Pictures;
    impl Http for Pictures {
        fn get(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn get_only_now(&self, _: &str, fits: &dyn Fn(&str) -> bool, _: u64) -> Result<Vec<u8>> {
            assert!(fits("https://cdn.example.com/a.png"));
            for not in ["https://api.github.com/user", "https://192.168.1.1/a.png", "http://cdn.example.com/a.png"] {
                assert!(!fits(not), "{not}");
            }
            Ok(vec![1])
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            unreachable!()
        }
    }
    let listing = sorted(vec![one("Example Quest PS5", 4000)], &game("Example Quest")).remove(0);
    assert_eq!(picture(&Pictures, &listing).unwrap(), [1]);
}

#[test]
fn a_copy_is_new_only_where_its_shop_says_so() {
    let state = |title: &str, said: &str| {
        sorted(vec![with(one(title, 4000), "condition", json!(said))], &game("Example Quest"))[0].condition
    };
    assert_eq!(state("Example Quest PS5", "new"), Condition::New);
    assert_eq!(state("Example Quest PS5", "used"), Condition::Used);
    assert_eq!(state("Example Quest PS5", ""), Condition::Unsaid);
    for title in [
        "Example Quest PS5 Used",
        "Example Quest PS5 Occasion",
        "Example Quest PS5 (d'occasion)",
        "Example Quest PS5 (gebrauchte)",
        "Example Quest PS5 (usagé)",
        "Example Quest PS5 (usados)",
        "Example Quest PS5 (Reconditionné)",
        "Example Quest PS5 (Segunda Mano)",
        "Example Quest PS5 (Pre-Played)",
        "Example Quest PS5 Loose",
        "Example Quest PS5 Disc Only",
        "Example Quest PS5 Like New",
        "Example Quest PS5 (Open Box)",
        "Example Quest PS5 (中古品)",
        "Example Quest PS5 (Pre-owned)",
        "Example Quest PS5 - Refurbished",
        "Example Quest PS5 [Second Hand]",
    ] {
        assert_eq!(state(title, ""), Condition::Used, "{title}");
        assert_eq!(state(title, "new"), Condition::Used, "{title}");
    }
    // Nor is one called used for saying that it is not, or for its maker's name.
    for title in ["Example Quest PS5 (Brand New, Never Opened)", "Example Quest PS5 (Un-Opened)"] {
        assert_eq!(state(title, "new"), Condition::New, "{title}");
    }
    let by = |title: &str| {
        let new = with(one(title, 4000), "condition", json!("new"));
        sorted(vec![new], &album("Example Songs", "Loose Test"))[0].condition
    };
    assert_eq!(by("Loose Test - Example Songs (180g Vinyl)"), Condition::New);
    assert_eq!(by("Loose Test - Example Songs LP - Loose"), Condition::Used);
    // Told of as one is that was handled, "new" is not believed.
    for title in [
        "Example Quest PS5 Tested",
        "Example Quest PS5 Game Only",
        "Example Quest PS5 - Very Good Condition",
        "Example Quest PS5 Tested Working",
    ] {
        assert_eq!(state(title, "new"), Condition::Unsaid, "{title}");
    }
}

#[test]
fn a_busy_server_is_said_to_be_busy() {
    let said = |code: u16| {
        let http = Counting { asked: AtomicUsize::new(0), code, last: Mutex::default() };
        let told = find(&http, "https://two.example.com", &game("Refused Quest")).unwrap_err().told("");
        (told.summary, told.action)
    };
    assert_eq!(said(429), ("The server is busy. Try again in a minute.".to_string(), Action::TryAgain));
    assert_eq!(said(503), ("The shops did not answer. Try again in a minute.".to_string(), Action::TryAgain));
    assert_eq!(said(404).0, "This server gives no listings.");
    // Trying again would not help there.
    let (told, action) = said(501);
    assert_eq!(told, "This server has no key that works, so it cannot ask the shops.");
    assert_ne!(action, Action::TryAgain);
}

#[test]
fn the_demo_has_made_up_shops() {
    let found = |title: &str| find(&crate::demo::DemoHttp, "https://copies.example.com", &game(title));
    let all = found("Hollow Peaks").unwrap().listings;
    let said: Vec<(&str, u64, &str)> =
        all.iter().map(|one| (one.format, one.price.hundredths, one.price.currency.as_str())).collect();
    assert_eq!(
        said,
        [
            // (The cheapest there is comes first, and with it all that is on the same.)
            ("PlayStation 5", 2499, "CAD"),
            ("PlayStation 5", 8999, "CAD"),
            ("PlayStation 5", 2999, "USD"),
            ("Nintendo Switch", 3499, "CAD"),
            ("Nintendo Switch", 4499, "CAD"),
        ]
    );
    assert!(found("Small Orchard").unwrap().listings.is_empty());
    assert!(found("Kiln and Kettle").is_err());
}
