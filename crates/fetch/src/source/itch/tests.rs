use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// itch.io, with made-up games in the shape its own answers had on 2026-12-29.
#[derive(Default)]
struct Site {
    pages: HashMap<String, String>,
    asked: Mutex<Vec<String>>,
}

impl Site {
    fn with(mut self, address: &str, answer: String) -> Site {
        self.pages.insert(address.to_string(), answer);
        self
    }
    fn game(self, key: &str, data: Value) -> Site {
        let address = format!("{}/data.json", page(key).unwrap());
        self.with(&address, data.to_string())
    }
}

impl Http for Site {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        self.pages.get(url).cloned().ok_or_else(|| Error::NotFound(url.to_string()))
    }
    fn download(&self, _: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

/// One game as a feed has it, all on one line.
fn item(key: &str, name: &str, price: &str, marks: &str, more: &str) -> String {
    let link = page(key).unwrap();
    format!(
        "<item><guid>{link}</guid><title>{name} {marks}</title><plainTitle>{name}</plainTitle>\
         <imageurl>https://img.itch.zone/aW1n/original/{name}.png</imageurl><price>{price}</price><currency>USD</currency>\
         <link>{link}</link><description><![CDATA[Boats &amp; tides.\n<img src=\"https://img.itch.zone/x.png\" alt=\"{name}\"/>]]>\
         </description><pubDate>Fri, 11 Dec 2020 02:30:01 GMT</pubDate>{more}</item>"
    )
}

fn feed(items: &[String]) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" ?><rss version=\"2.0\"><channel><title>Top games - itch.io</title>\
         <link>https://itch.io/games</link>{}</channel></rss>",
        items.concat()
    )
}

fn on(systems: &str) -> String {
    let each: String = systems.split(' ').map(|system| format!("<{system}>yes</{system}>")).collect();
    format!("<platforms>{each}</platforms>")
}

fn data(id: u64, name: &str, price: Option<&str>, tags: &[&str]) -> Value {
    let mut said = serde_json::json!({
        "id": id, "title": name, "tags": tags,
        "authors": [{ "url": "https://glasswing.itch.io", "name": "Glasswing" }],
        "cover_image": "https://img.itch.zone/aW1n/315x250%23c/cover.png",
        "screenshots": ["https://img.itch.zone/a/347x500/1.png", "https://elsewhere.example/2.png"],
        "links": { "self": "https://glasswing.itch.io/tidewater" },
    });
    // (An empty list, as itch.io writes one.)
    if tags.is_empty() {
        said["tags"] = serde_json::json!({});
    }
    if let Some(price) = price {
        said["price"] = price.into();
    }
    said
}

fn linux() -> Platform {
    let mut platform = Platform::preset("linux-x64-debian").unwrap();
    platform.linux.as_mut().unwrap().windows = true;
    platform
}

fn itch(site: Site, platform: &Platform) -> (Itch, Arc<Site>) {
    let site = Arc::new(site);
    (Itch::new(site.clone(), platform), site)
}

/// The files of one game, for whoever is signed in.
struct Signed(Vec<ItchUpload>, Mutex<Vec<(u64, Option<u64>)>>);

impl ItchFiles for Signed {
    fn files(&self, game: u64, download_key: Option<u64>) -> Result<Vec<ItchUpload>> {
        self.1.lock().unwrap().push((game, download_key));
        Ok(self.0.clone())
    }
}

fn file(id: u64, name: &str, systems: &str, version: &str, published: &str) -> ItchUpload {
    let has = |system: &str| systems.contains(system);
    ItchUpload {
        id,
        file: name.into(),
        size: 1000 + id,
        systems: ItchSystems { windows: has("windows"), mac: has("mac"), linux: has("linux"), android: has("android") },
        demo: false,
        version: version.into(),
        published: published.into(),
    }
}

#[test]
fn a_games_address_and_its_key_are_the_same_thing() {
    assert_eq!(key_of("https://Glasswing.itch.io/tidewater?ref=x").as_deref(), Some("glasswing/tidewater"));
    assert_eq!(key_of("http://glasswing.itch.io/tidewater/devlog/1").as_deref(), Some("glasswing/tidewater"));
    assert_eq!(page("glasswing/tidewater").as_deref(), Some("https://glasswing.itch.io/tidewater"));
    for other in [
        "https://itch.io/games/free",
        "https://glasswing.itch.io/",
        "https://glasswing.itch.io.example.org/tidewater",
        "https://www.itch.io/tidewater",
        "https://a.b.itch.io/tidewater",
        "https://user@glasswing.itch.io/tidewater",
        "https://glasswing.itch.io/%2e%2e",
        "tidewater",
    ] {
        assert_eq!(key_of(other), None, "{other}");
    }
    let id = AppId::from_user_input("https://glasswing.itch.io/tidewater").unwrap();
    assert_eq!(id.to_string(), "itch:glasswing/tidewater");
    assert_eq!(AppId::parse(&id.to_string()), Some(id.clone()));
    assert_eq!(crate::model::source_page(&id, "").as_deref(), Some("https://glasswing.itch.io/tidewater"));
}

#[test]
fn a_feed_is_read_game_by_game_and_a_broken_one_costs_only_itself() {
    let sale = "<discountpercent>20</discountpercent><fullPrice>$4.99</fullPrice>\
                <saleends>Tue, 05 Jan 2027 18:00:00 GMT</saleends>";
    let text = feed(&[
        item(
            "glasswing/tidewater",
            "Tidewater",
            "$3.99",
            "[20% Off] [$3.99] [Shooter] [Linux]",
            &format!("{sale}{}", on("linux windows")),
        ),
        "<item><plainTitle>No address</plainTitle></item>".to_string(),
        item("glasswing/lantern", "Lantern", "$0.00", "[Free] [Adventure]", &on("html")),
        item("glasswing/reef", "Reef", "9.00€", "", &on("osx")),
        "<item><guid>https://elsewhere.example/x</guid><plainTitle>Elsewhere</plainTitle></item>".to_string(),
    ]);
    let found = read_feed(&text);
    assert_eq!(found.iter().map(|game| game.name.as_str()).collect::<Vec<_>>(), ["Tidewater", "Lantern", "Reef"]);
    let first = &found[0];
    assert_eq!((first.genre.as_str(), first.about.as_str()), ("Shooter", "Boats & tides."));
    assert_eq!(first.price.as_deref(), Some("$3.99"));
    assert_eq!(first.discount, Some(Discount { percent: 20, was: "$4.99".into() }));
    assert_eq!(first.sale_ends, Some(1_799_172_000));
    assert_eq!(first.published, "2020-12-11");
    assert!(first.systems.linux && first.systems.windows && !first.systems.mac && !first.html);
    assert_eq!(found[1].price.as_deref(), Some("Free"));
    assert!(found[1].html && found[1].discount.is_none());
    assert_eq!(found[2].price.as_deref(), Some("9.00€"));
    // One cut off in the middle, and one far too long.
    assert_eq!(read_feed(&text[..text.len() / 2]).len(), 1);
    let many: Vec<String> = (0..500).map(|n| item(&format!("glasswing/g{n}"), "Many", "$0.00", "", "")).collect();
    assert_eq!(read_feed(&feed(&many)).len(), MOST);
}

/// The feeds list games for adults beside the rest and say nothing of it.
#[test]
fn a_game_is_listed_only_once_its_tags_were_read() {
    let games = [
        item("glasswing/tidewater", "Tidewater", "$3.99", "[Shooter]", &on("windows")),
        item("glasswing/grown", "Grown", "$3.99", "[Visual Novel]", &on("linux")),
        item("glasswing/silent", "Silent", "$3.99", "", &on("linux")),
        item("glasswing/applefall", "Applefall", "$3.99", "", &on("osx")),
    ];
    let site = Site::default()
        .with("https://itch.io/games/top-sellers.xml", feed(&games))
        .game("glasswing/tidewater", data(7, "Tidewater", Some("$3.99"), &["shooter", "boomer-shooter"]))
        .game("glasswing/grown", data(8, "Grown", Some("$3.99"), &["adult", "visual-novel"]));
    let (source, site) = itch(site, &linux());
    let browsed = source.browse("games", None, 10).unwrap();
    let listed: Vec<(&str, bool)> = browsed.apps.iter().map(|app| (app.name.as_str(), app.adult)).collect();
    assert_eq!(listed, [("Tidewater", false), ("Grown", true)], "one that says nothing is not listed");
    let app = &browsed.apps[0];
    assert_eq!(
        (app.author.as_str(), app.game_kind, app.summary.as_str()),
        ("Glasswing", Some("shooter"), "Boats & tides.")
    );
    assert_eq!(app.warning.as_deref(), Some(ON_LINUX));
    assert!(!site.asked.lock().unwrap().iter().any(|url| url.contains("applefall")), "it does not run here");
    for (tags, name, adult) in [
        (vec!["NSFW"], "Tide", true),
        (vec!["adventure"], "Tide", false),
        (vec![], "Tide hentai", true),
        (vec!["adulting"], "Tide", false),
    ] {
        let tags: Vec<String> = tags.into_iter().map(str::to_string).collect();
        assert_eq!(for_adults(&tags, &[name]), adult, "{tags:?} {name}");
    }
}

#[test]
fn a_list_goes_on_a_third_of_a_page_at_a_time_and_ends() {
    let named = |from: usize, to: usize| -> Vec<String> {
        (from..to).map(|n| item(&format!("glasswing/g{n}"), "Reef", "$1.00", "", &on("linux"))).collect()
    };
    let mut site = Site::default()
        .with("https://itch.io/games/on-sale.xml", feed(&named(0, 36)))
        .with("https://itch.io/games/on-sale.xml?page=2", feed(&named(36, 41)));
    for n in 0..41 {
        site = site.game(&format!("glasswing/g{n}"), data(n + 1, "Reef", None, &[]));
    }
    let (source, _) = itch(site, &linux());
    let page = |n| source.shelf("sale", n).unwrap().map(|(apps, last)| (apps[0].id.key.clone(), apps.len(), last));
    assert_eq!(page(1), Some(("glasswing/g0".into(), 12, false)));
    assert_eq!(page(3), Some(("glasswing/g24".into(), 12, false)));
    assert_eq!(page(4), Some(("glasswing/g36".into(), 5, true)));
    assert_eq!(page(5), None);
    assert!(source.shelf("sale", 7).is_err(), "no answer is not the end of the list");
    assert!(source.shelf("elsewhere", 1).unwrap().is_none());
}

#[test]
fn a_list_is_asked_for_the_system_where_few_of_its_games_run() {
    let at = |preset: &str, list| {
        itch(Site::default(), &Platform::preset(preset).unwrap())
            .0
            .address(list, 1)
            .replace("https://itch.io/games/", "")
    };
    assert_eq!(at("android-arm64", FREE), "free/platform-android.xml");
    assert_eq!(at("android-arm64", "genre-rpg"), "platform-android/genre-rpg.xml");
    assert_eq!(at("windows-x64", "genre-rpg"), "genre-rpg.xml");
    assert_eq!(itch(Site::default(), &linux()).0.address(TOP, 2), "https://itch.io/games/top-sellers.xml?page=2");
}

#[test]
fn signed_out_a_game_has_its_page_and_nothing_to_download() {
    let site = Site::default()
        .with(
            "https://itch.io/games/free.xml",
            feed(&[item("glasswing/tidewater", "Tidewater", "$0.00", "", &on("windows"))]),
        )
        .game("glasswing/tidewater", data(7, "Tidewater", Some("$0.00"), &[]));
    let (source, _) = itch(site, &linux());
    assert_eq!(source.searches(), Searches::NothingSignedOut);
    assert!(source.search("tidewater", 5).unwrap().is_empty());
    let release = source.releases("glasswing/tidewater").unwrap().remove(0);
    assert_eq!(release.version, "latest");
    assert_eq!(release.assets.len(), 1);
    assert_eq!(release.assets[0].url, "https://glasswing.itch.io/tidewater");
    let plan = crate::plan::plan(&release.assets[0], release.assets[0].info.as_ref().unwrap(), &linux());
    assert_eq!((plan.action, plan.verb.as_str()), (crate::plan::Action::OpenStore, "Get it on itch.io"));
    assert!(crate::plan::store_link_ok(&release.assets[0].url));
    for no in
        ["https://glasswing.itch.io/tidewater/purchase", "http://glasswing.itch.io/tidewater", "https://itch.io/x"]
    {
        assert!(!crate::plan::store_link_ok(no), "{no}");
    }
    assert!(source.releases("glasswing/none").is_err());
}

#[test]
fn signed_in_a_free_games_files_are_offered_and_a_sold_ones_are_not() {
    let site = Site::default()
        .game("glasswing/tidewater", data(7, "Tidewater", Some("$0.00"), &[]))
        .game("glasswing/reef", data(9, "Reef", Some("$5.00"), &[]));
    let (source, _) = itch(site, &linux());
    let files = Arc::new(Signed(
        vec![
            file(80, "tidewater-a-old.zip", "linux", "0.9", "2026-01-01"),
            file(81, "tidewater-z-new.zip", "linux windows", "1.2", "2026-02-02"),
            ItchUpload { demo: true, ..file(82, "tidewater-demo.zip", "linux mac", "demo", "2026-03-03") },
            file(83, "tidewater.exe", "windows", "1.1", "2026-02-01"),
            file(84, "tidewater.apk", "android", "1.1", "2026-02-01"),
            file(85, "manual.pdf", "linux", "1.1", "2026-04-01"),
            file(86, "tidewater.7z", "linux", "1.1", "2026-02-01"),
            file(87, "tidewater-unmarked.zip", "", "1.1", "2026-02-01"),
        ],
        Default::default(),
    ));
    *source.mine.write().unwrap() = Mine { owned: Vec::new(), files: Some(files.clone()) };
    let release = source.releases("glasswing/tidewater").unwrap().remove(0);
    let formats: Vec<(&str, Format)> =
        release.assets.iter().map(|asset| (asset.name.as_str(), asset.info.as_ref().unwrap().format)).collect();
    assert!(formats.contains(&("tidewater.exe", Format::ItchGame)));
    assert!(formats.contains(&("tidewater.apk", Format::Apk)));
    assert!(formats.contains(&("tidewater.7z", Format::Archive)), "to download, since it is not unpacked here");
    assert!(!formats.iter().any(|(name, _)| name.contains("manual") || name.contains("unmarked")));
    // The demo is there for the Mac alone, which has no whole one.
    let demos: Vec<&Asset> = release.assets.iter().filter(|asset| asset.name.contains("demo")).collect();
    assert_eq!(demos.len(), 1);
    assert_eq!(demos[0].info.as_ref().unwrap().os, TargetOs::Known(Os::MacOs));
    // The newest for this system leads, though its name comes last, and gives the version.
    let catalog = crate::catalog::Catalog::demo(linux());
    let first = catalog.resolve_release(&release).options.remove(0);
    assert_eq!((first.asset.name.as_str(), first.plan.action), ("tidewater-z-new.zip", crate::plan::Action::ItchGame));
    assert_eq!((release.version.as_str(), release.published.as_str()), ("1.2", "2026-02-02"));
    let read = ItchDownload::read(&first.asset.url).unwrap();
    assert_eq!(read, ItchDownload { game: 7, upload: 81, download_key: 0, os: Os::Linux });
    // One that is sold, and not theirs: itch.io is not even asked.
    let sold = source.releases("glasswing/reef").unwrap().remove(0);
    assert!(sold.assets.iter().all(|asset| asset.info.as_ref().unwrap().format == Format::StoreApp));
    assert_eq!(*files.1.lock().unwrap(), [(7, None)]);
    // Theirs: by their own key.
    let own =
        ItchGame { key: "glasswing/reef".into(), id: 9, download_key: 55, title: "Reef".into(), ..Default::default() };
    source.mine.write().unwrap().owned = vec![own];
    let mine = source.releases("glasswing/reef").unwrap().remove(0);
    assert_eq!(files.1.lock().unwrap().last(), Some(&(9, Some(55))));
    assert!(mine.assets.iter().any(|asset| asset.url.starts_with("itch-upload://9/81/55/")));
    assert_eq!(source.searches(), Searches::Owned);
}

#[test]
fn a_sign_in_that_ran_out_leaves_a_game_its_page() {
    struct Refuses(fn() -> Error);
    impl ItchFiles for Refuses {
        fn files(&self, _: u64, _: Option<u64>) -> Result<Vec<ItchUpload>> {
            Err(self.0())
        }
    }
    let (source, _) = itch(Site::default().game("glasswing/tidewater", data(7, "Tidewater", None, &[])), &linux());
    let with = |why: fn() -> Error| {
        source.mine.write().unwrap().files = Some(Arc::new(Refuses(why)));
        source.releases("glasswing/tidewater")
    };
    let release = with(|| crate::told::Told::new("Sign in to itch.io first.").into()).unwrap().remove(0);
    assert_eq!((release.version.as_str(), release.assets[0].name.as_str()), ("latest", "Get it on itch.io"));
    // Out of reach is another thing: it may have files.
    assert!(with(|| Error::Network("no network".into())).is_err());
}

#[test]
fn what_is_owned_is_found_by_name_and_keeps_its_page_when_itch_has_none() {
    let (source, _) = itch(Site::default(), &linux());
    let own = |key: &str, title: &str, kind: &str| ItchGame {
        key: key.into(),
        id: 9,
        title: title.into(),
        kind: kind.into(),
        ..Default::default()
    };
    let owned = vec![own("glasswing/reef", "Reef™ Tides", "game"), own("glasswing/brushes", "Tide Brushes", "assets")];
    *source.mine.write().unwrap() = Mine { owned, files: None };
    let found = source.search("reef tides", 5).unwrap();
    assert_eq!(found.iter().map(|app| app.id.key.as_str()).collect::<Vec<_>>(), ["glasswing/reef"]);
    assert!(found[0].adult, "nothing says that it is not");
    assert!(source.search("brushes", 5).unwrap()[0].categories.is_empty(), "not a game");
    assert_eq!(source.releases("glasswing/reef").unwrap()[0].version, "latest");
    // And opened, which an update of it needs.
    let (shop, id) = (catalog(Site::default()), AppId::new(SourceKind::Itch, "glasswing/reef"));
    let files = Arc::new(Signed(vec![file(81, "reef.zip", "linux", "1.3", "2026-02-02")], Default::default()));
    shop.set_itch(vec![own("glasswing/reef", "Reef™ Tides", "game")], Some(files));
    let shown = shop.details(&id).unwrap();
    assert!(shown.summary.adult && shown.summary.name.starts_with("Reef"), "{:?}", shown.summary);
    assert!(matches!(shop.check_update(&id, "1.2"), crate::catalog::UpdateStatus::Available { .. }));
    assert!(shop.prices(SourceKind::Itch, &["glasswing/reef".into()]).is_empty(), "not a price of nothing");
    assert!(shop.details(&AppId::new(SourceKind::Itch, "glasswing/none")).is_err(), "not theirs, and not there");
}

/// Anybody puts anything up on itch.io, and calls themselves anything beside it.
#[test]
fn a_strangers_upload_does_not_stand_on_a_known_games_card() {
    let at = |kind, key: &str, maker: &str| {
        let mut app = AppSummary::new(AppId::new(kind, key), "Tidewater");
        app.author = maker.into();
        app.categories = vec!["games"];
        app
    };
    let theirs = |key: &str, maker: &str, owned: bool| {
        let mut app = at(SourceKind::Itch, key, maker);
        app.homepage = page(key).unwrap();
        AppSummary { owned, ..app }
    };
    // One store that names its maker by a page on itch.io, and a catalog of programs.
    let mut steam = at(SourceKind::Steam, "123", "Glasswing Studio");
    steam.homepage = "https://glasswing.itch.io/other".into();
    for known in [steam, at(SourceKind::Flathub, "org.glasswing.Tidewater", "Glasswing Studio")] {
        for (key, maker, owned, one) in [
            ("glasswing/tidewater", "Whoever", true, true),
            ("glasswing/tidewater", "Glasswing Studio", false, false),
            ("stranger/tidewater", "Glasswing Studio", true, false),
            ("stranger/tidewater", "Stranger", true, false),
            ("studio/tidewater", "Glasswing Studio", true, false),
        ] {
            let itch = theirs(key, maker, owned);
            let cards = if one { 1 } else { 2 };
            for both in [vec![itch.clone(), known.clone()], vec![known.clone(), itch.clone()]] {
                let first = both[0].id.to_string();
                assert_eq!(crate::merge::same_app(&both[0], &both[1]), one, "{key} {maker} {owned}, first {first}");
                assert_eq!(crate::merge::group_on(both, false).len(), cards, "{key} {maker} {owned}, first {first}");
            }
        }
    }
    assert_eq!(crate::merge::game_key(&theirs("glasswing/tidewater", "Glasswing", true)), None, "nor by name alone");
}

fn catalog(site: Site) -> crate::catalog::Catalog {
    crate::catalog::Catalog::of_itch(Arc::new(site), linux())
}

#[test]
fn the_adult_switch_and_family_mode_hold_here_too() {
    let games = [
        item("glasswing/tidewater", "Tidewater", "$0.00", "", &on("linux")),
        item("glasswing/grown", "Grown", "$0.00", "", &on("linux")),
    ];
    let site = || {
        Site::default()
            .with("https://itch.io/games/new-and-popular.xml", feed(&games))
            .with("https://itch.io/games/free/tag-gameboy-rom.xml", feed(&games))
            .game("glasswing/tidewater", data(7, "Tidewater", None, &[]))
            .game("glasswing/grown", data(8, "Grown", None, &["porn"]))
    };
    let names = |apps: Vec<AppSummary>| apps.into_iter().map(|app| app.name).collect::<Vec<_>>();
    let mut shop = catalog(site());
    assert_eq!(names(shop.browse(SourceKind::Itch, 10)), ["Tidewater"]);
    assert_eq!(names(shop.console_games("gb", 10)), ["Tidewater"]);
    assert!(shop.console_games("psx", 10).is_empty());
    let mut policy = crate::parental::Policy { adult_on_home: true, ..Default::default() };
    shop.set_parental(policy);
    assert_eq!(names(shop.browse(SourceKind::Itch, 10)), ["Tidewater", "Grown"]);
    policy = crate::parental::Policy { family_mode: true, ..Default::default() };
    shop.set_parental(policy);
    assert_eq!(names(shop.browse(SourceKind::Itch, 10)), ["Tidewater"]);
    assert!(shop.details(&AppId::new(SourceKind::Itch, "glasswing/grown")).is_err());
    // By age nobody there vouches for anything.
    shop.set_parental(crate::parental::Policy { up_to_age: Some(12), ..policy });
    assert!(shop.browse(SourceKind::Itch, 10).is_empty() && shop.console_games("gb", 10).is_empty());
}

#[test]
fn an_update_is_offered_by_the_version_of_the_file_and_only_signed_in() {
    let site = Site::default().game("glasswing/tidewater", data(7, "Tidewater", None, &[]));
    let shop = catalog(site);
    let id = AppId::new(SourceKind::Itch, "glasswing/tidewater");
    let signed_out = shop.check_update(&id, "1.2");
    assert!(
        matches!(&signed_out, crate::catalog::UpdateStatus::Unknown(why) if why.contains("Sign in to itch.io")),
        "{signed_out:?}"
    );
    let files = |version: &str| -> Option<Arc<dyn ItchFiles>> {
        Some(Arc::new(Signed(
            vec![file(81, "tidewater-linux.zip", "linux", version, "2026-02-02")],
            Default::default(),
        )))
    };
    shop.set_itch(Vec::new(), files("1.2"));
    assert_eq!(shop.check_update(&id, "1.2"), crate::catalog::UpdateStatus::UpToDate);
    shop.set_itch(Vec::new(), files("1.3"));
    let newer = shop.check_update(&id, "1.2");
    assert!(matches!(&newer, crate::catalog::UpdateStatus::Available { version, .. } if version == "1.3"), "{newer:?}");
}

#[test]
fn a_games_tags_are_asked_for_a_few_at_a_time() {
    struct Slow(AtomicUsize, AtomicUsize);
    impl Http for Slow {
        fn get(&self, url: &str) -> Result<String> {
            if url.ends_with(".xml") {
                let games: Vec<String> =
                    (0..36).map(|n| item(&format!("glasswing/g{n}"), "Reef", "$0.00", "", &on("linux"))).collect();
                return Ok(feed(&games));
            }
            let now = self.0.fetch_add(1, Ordering::SeqCst) + 1;
            self.1.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.0.fetch_sub(1, Ordering::SeqCst);
            Ok(data(7, "Reef", None, &[]).to_string())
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
    let slow = Arc::new(Slow(AtomicUsize::new(0), AtomicUsize::new(0)));
    let rows = Itch::new(slow.clone(), &linux()).collections(30);
    assert!(rows.iter().all(|(_, apps)| apps.len() == ROW), "a row is short, whatever is asked for");
    assert!(slow.1.load(Ordering::SeqCst) <= super::super::LISTS_AT_ONCE);
}

#[test]
fn signed_out_nothing_is_offered_with_the_old_sign_in() {
    let shop = catalog(Site::default().game("glasswing/tidewater", data(7, "Tidewater", None, &[])));
    let id = AppId::new(SourceKind::Itch, "glasswing/tidewater");
    let files = Arc::new(Signed(vec![file(81, "t-linux.zip", "linux", "1.2", "2026-02-02")], Default::default()));
    let own = ItchGame { key: "glasswing/reef".into(), id: 9, title: "Reef".into(), ..Default::default() };
    shop.set_itch(vec![own], Some(files.clone()));
    assert_eq!(shop.check_update(&id, "1.2"), crate::catalog::UpdateStatus::UpToDate);
    let asked = files.1.lock().unwrap().len();
    shop.set_itch(Vec::new(), None);
    assert!(matches!(shop.check_update(&id, "1.2"), crate::catalog::UpdateStatus::Unknown(_)));
    assert_eq!(files.1.lock().unwrap().len(), asked);
    assert_eq!(shop.searches(SourceKind::Itch), Searches::NothingSignedOut);
}

#[test]
fn each_word_makers_tag_games_for_adults_with_counts_and_so_does_the_games_line() {
    let tags = [
        "adult",
        "nsfw",
        "18",
        "18-plus",
        "r18",
        "erotic",
        "erotica",
        "eroge",
        "hentai",
        "porn",
        "lewd",
        "sex",
        "sexual-content",
        "sexual",
        "ecchi",
        "bdsm",
        "fetish", // (not shown)
    ];
    for tag in tags {
        assert!(for_adults(&["puzzle".into(), tag.to_uppercase()], &["Tide"]), "{tag}");
    }
    assert!(for_adults(&[], &["Tide", "A hentai story"]));
    // The line is the feed's, and reaches the list.
    let listed =
        item("glasswing/tide", "Tide", "$0.00", "", &on("linux")).replace("Boats &amp; tides.", "A hentai story");
    let site = Site::default()
        .with("https://itch.io/games/top-sellers.xml", feed(&[listed]))
        .game("glasswing/tide", data(7, "Tide", None, &["puzzle"]));
    assert!(itch(site, &linux()).0.browse("games", None, 5).unwrap().apps[0].adult);
}

#[test]
fn where_a_file_lies_is_asked_through_the_cache_too() {
    struct Leads;
    impl Http for Leads {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.into()))
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            unreachable!()
        }
        fn signed_leads_to(&self, _: &str, by: &str) -> Result<String> {
            Ok(by.to_string())
        }
    }
    let dir = std::env::temp_dir().join(format!("crumpet-itch-cache-{}", std::process::id()));
    let http = crate::http::CachedHttp::new(Leads, dir.clone(), std::time::Duration::from_secs(1));
    assert_eq!(http.signed_leads_to("https://api.itch.io/x", "k").unwrap(), "k");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A whole price taken off: what a list of giveaways needs of each game. [Made up in the shape
/// of the smaller cuts seen on 2026-12-29.]
#[test]
fn a_game_given_away_for_a_while_has_its_usual_price_and_its_end() {
    let sale = |ends: &str| {
        let more = format!("<discountpercent>100</discountpercent><fullPrice>$4.99</fullPrice>{ends}{}", on("linux"));
        read_feed(&feed(&[item("glasswing/tidewater", "Tidewater", "$0.00", "[100% Off]", &more)])).remove(0)
    };
    let given = sale("<saleends>Tue, 05 Jan 2027 18:00:00 GMT</saleends>");
    let whole = Some(Discount { percent: 100, was: "$4.99".into() });
    assert_eq!((given.price.as_deref(), &given.discount), (Some("Free"), &whole));
    assert_eq!((given.sale_ends, sale("").sale_ends), (Some(1_799_172_000), None));
    let mut said = data(7, "Tidewater", Some("$0.00"), &[]);
    said["original_price"] = "$4.99".into();
    said["sale"] = serde_json::json!({ "id": 5, "rate": 100, "end_date": "2027-01-05 18:00:00" });
    let site = Site::default().game("glasswing/tidewater", said);
    let (source, _) = itch(site, &linux());
    let app = source.summary("glasswing/tidewater").unwrap();
    assert_eq!((app.price.as_deref(), app.discount), (Some("Free"), whole));
    assert_eq!(source.standing("glasswing/tidewater", "en").sale_ends, Some(1_799_172_000));
    // One that never costs anything is not on sale.
    assert_eq!(read_feed(&feed(&[item("glasswing/reef", "Reef", "$0.00", "", "")]))[0].discount, None);
}

/// A game in the list of sales whose whole price is taken off, and its page. `day`: where its
/// end is said, of the list and of the page.
fn given_away(id: u64, key: &str, name: &str, was: &str, day: (bool, bool)) -> (String, Value) {
    let end = crate::library::now_unix() as i64 + 5 * 86_400;
    let end = crate::model::date_from_unix(end);
    let in_list = if day.0 { format!("<saleends>{end} 18:00:00</saleends>") } else { String::new() };
    let more = format!("<discountpercent>100</discountpercent><fullPrice>{was}</fullPrice>{in_list}{}", on("linux"));
    let mut said = data(id, name, Some("$0.00"), &[]);
    said["original_price"] = was.into();
    said["sale"] = serde_json::json!({ "id": 5, "rate": 100 });
    if day.1 {
        said["sale"]["end_date"] = format!("{end} 18:00:00").into();
    }
    (item(key, name, "$0.00", "", &more), said)
}

/// `count` of those, one after another.
fn many_given_away(site: Site, name: &str, count: usize, day: (bool, bool)) -> (Site, Vec<String>) {
    (0..count).fold((site, Vec::new()), |(site, mut lines), at| {
        let key = format!("stranger/{}-{at}", name.to_lowercase());
        let (line, said) = given_away(100 + at as u64, &key, &format!("{name} {at}"), "$4.99", day);
        lines.push(line);
        (site.game(&key, said), lines)
    })
}

fn names_given(source: &Itch, limit: usize) -> Vec<String> {
    source.giveaways(limit).into_iter().map(|one| one.app.name).collect()
}

/// How many pages of the list were asked for, and how many games' own. (Each of those is asked
/// for more than once here; an app keeps the answer.)
fn looked_up(site: &Site) -> (usize, usize) {
    let asked = site.asked.lock().unwrap();
    let games: std::collections::HashSet<&String> = asked.iter().filter(|url| url.ends_with("data.json")).collect();
    (asked.iter().filter(|url| url.contains("on-sale")).count(), games.len())
}

const SALES: [&str; 3] = [
    "https://itch.io/games/on-sale.xml",
    "https://itch.io/games/on-sale.xml?page=2",
    "https://itch.io/games/on-sale.xml?page=3",
];

/// Neither the list nor the page says whether its maker lets people keep it.
#[test]
fn a_giveaway_is_not_said_to_be_kept() {
    let (line, said) = given_away(7, "glasswing/tidewater", "Tidewater", "$4.99", (true, true));
    let site = Site::default().with(SALES[0], feed(&[line])).game("glasswing/tidewater", said);
    let (source, _) = itch(site, &linux());
    assert_eq!(source.giveaways(10)[0].keeps, Keeps::Unsaid);
}

/// One that never cost anything can be in the list of sales too: nothing is taken off it.
#[test]
fn a_game_that_usually_costs_nothing_is_not_given_away() {
    let (line, said) = given_away(7, "glasswing/reef", "Reef", "$0.00", (true, true));
    // (Also where only its page says so.)
    let (other, _) = given_away(8, "glasswing/orchard", "Orchard", "$4.99", (true, true));
    let site = Site::default()
        .with(SALES[0], feed(&[line, other]))
        .game("glasswing/reef", said.clone())
        .game("glasswing/orchard", said);
    let (source, site) = itch(site, &linux());
    assert_eq!(names_given(&source, 10), [""; 0]);
    let asked = |name: &str| site.asked.lock().unwrap().iter().any(|address| address.contains(name));
    assert!(asked("orchard") && !asked("reef"), "the list says of that one that it costs nothing anyway");
    assert_eq!(source.summary("glasswing/reef").unwrap().discount, None);
}

/// One entry nobody can read does not make a full page the last.
#[test]
fn a_page_is_counted_with_what_could_not_be_read_of_it() {
    let (line, said) = given_away(7, "glasswing/tidewater", "Tidewater", "$4.99", (true, true));
    let small = |at: usize| item(&format!("stranger/game-{at}"), &format!("Game {at}"), "$3.99", "", &on("linux"));
    let mut first: Vec<String> = (0..PAGE).map(small).collect();
    first[7] = "<item><title>broken</title></item>".into();
    let site =
        Site::default().with(SALES[0], feed(&first)).with(SALES[1], feed(&[line])).game("glasswing/tidewater", said);
    let (source, _) = itch(site, &linux());
    assert_eq!(names_given(&source, 10), ["Tidewater"]);
    // Nor its last third, or a third of which nothing could be read, the end of a shelf.
    assert!(!source.shelf("sale", 3).unwrap().unwrap().1);
    let nothing = "<item><title>broken</title></item>".to_string();
    let mut first: Vec<String> = (0..2 * ROW).map(small).collect();
    first.resize(PAGE, nothing);
    let (source, _) = itch(Site::default().with(SALES[0], feed(&first)), &linux());
    assert_eq!(source.shelf("sale", 3).unwrap(), Some((Vec::new(), false)));
}

/// Of a page of those that say no end, most may cost nothing for good.
#[test]
fn those_with_an_end_are_looked_at_first() {
    let (site, lines) = many_given_away(Site::default(), "Endless", PAGE, (false, false));
    let (line, said) = given_away(7, "glasswing/tidewater", "Tidewater", "$4.99", (true, true));
    let site = site.with(SALES[0], feed(&lines)).with(SALES[1], feed(&[line])).game("glasswing/tidewater", said);
    let (source, site) = itch(site, &linux());
    assert_eq!(names_given(&source, 50), ["Tidewater"]);
    assert_eq!(looked_up(&site), (2, PAGE), "and no more than a page of them");
}

/// Each takes a question of its own: a row is enough, whatever the list holds. What is for
/// adults, which most people are not shown, fills none.
#[test]
fn no_more_are_looked_up_than_fill_a_row() {
    let (mut site, mut lines) = many_given_away(Site::default(), "Game", PAGE, (true, true));
    let (source, asked) = itch(site.with(SALES[0], feed(&lines)), &linux());
    assert_eq!(names_given(&source, 50).len(), ROW);
    assert_eq!(looked_up(&asked), (1, ROW), "a whole page of them is enough to look at");

    site = Site::default();
    lines.clear();
    for at in 0..2 * ROW {
        let key = format!("stranger/game-{at}");
        let (line, mut said) = given_away(100 + at as u64, &key, &format!("Game {at}"), "$4.99", (true, true));
        if at < ROW {
            said["tags"] = serde_json::json!(["Adult"]);
        }
        lines.push(line);
        site = site.game(&key, said);
    }
    let (source, _) = itch(site.with(SALES[0], feed(&lines)), &linux());
    assert_eq!(source.giveaways(50).iter().filter(|one| !one.app.adult).count(), ROW);
}

/// Three pages are looked through, and a game that is on two of them is one game. One that is
/// over by the list's own word is not asked about.
#[test]
fn three_pages_are_looked_through_and_each_game_is_told_of_once() {
    let small = |at: usize| item(&format!("stranger/game-{at}"), &format!("Game {at}"), "$3.99", "", &on("linux"));
    let (line, said) = given_away(7, "glasswing/tidewater", "Tidewater", "$4.99", (false, true));
    let (third, third_said) = given_away(8, "glasswing/windmill", "Windmill", "$4.99", (false, true));
    let (over, over_said) = given_away(9, "glasswing/reef", "Reef", "$4.99", (true, true));
    let year = over.split_once("<saleends>").unwrap().1[..4].to_string();
    let over = over.replace(&format!("<saleends>{year}"), "<saleends>2020");
    let mut pages: [Vec<String>; 2] = std::array::from_fn(|page| (1..PAGE).map(|at| small(page * PAGE + at)).collect());
    pages[0].extend([line.clone(), over]);
    pages[1].push(line);
    let site = Site::default()
        .with(SALES[0], feed(&pages[0]))
        .with(SALES[1], feed(&pages[1]))
        .with(SALES[2], feed(&[third]))
        .game("glasswing/tidewater", said)
        .game("glasswing/reef", over_said)
        .game("glasswing/windmill", third_said);
    let (source, site) = itch(site, &linux());
    assert_eq!(names_given(&source, 50), ["Tidewater", "Windmill"]);
    assert!(!site.asked.lock().unwrap().iter().any(|address| address.contains("reef")));
}

/// Nothing of itch.io's is shown with an age chosen in Family mode: it is not asked either.
#[test]
fn what_is_given_away_is_not_asked_for_with_an_age_chosen() {
    let (line, said) = given_away(7, "glasswing/tidewater", "Tidewater", "$4.99", (true, true));
    let site = Site::default().with(SALES[0], feed(&[line])).game("glasswing/tidewater", said);
    let (source, site) = itch(site, &linux());
    let sources: Vec<Arc<dyn Source>> = vec![Arc::new(source)];
    let mut shop = crate::Catalog::with_sources(linux(), site.clone(), sources, Default::default());
    let family = crate::parental::Policy { family_mode: true, up_to_age: Some(12), ..Default::default() };
    shop.set_parental(family);
    assert!(shop.giveaways(10).is_empty());
    assert_eq!(*site.asked.lock().unwrap(), [""; 0]);
    // Without one it is.
    shop.set_parental(crate::parental::Policy { up_to_age: None, ..family });
    assert_eq!(shop.giveaways(10).len(), 1);
}

/// The list of sales says which games to look at, and each game's own page what is so.
#[test]
fn what_is_given_away_until_a_day_is_listed_as_that() {
    let now = crate::library::now_unix() as i64;
    let at = |days: i64| format!("{} 18:00:00", crate::model::date_from_unix(now + days * 86_400));
    let cut = |percent: u8, systems: &str| {
        format!("<discountpercent>{percent}</discountpercent><fullPrice>$4.99</fullPrice>{}", on(systems))
    };
    let mut site = Site::default();
    let mut lines = Vec::new();
    // (One whose sale is whole by its page, which has a price all the same.)
    let odd = "Odd";
    let mut add = |name: &str, listed: u8, systems: &str, rate: Option<(u8, Option<i64>)>, tags: &[&str]| {
        let key = format!("glasswing/{}", name.to_lowercase());
        lines.push(item(&key, name, "$0.00", "", &cut(listed, systems)));
        let price = if rate.is_some_and(|(rate, _)| rate == 100) && name != odd { "$0.00" } else { "$2.49" };
        let mut said = data(lines.len() as u64, name, Some(price), tags);
        if let Some((rate, ends)) = rate {
            said["original_price"] = "$4.99".into();
            said["sale"] = serde_json::json!({ "id": 5, "rate": rate });
            if let Some(days) = ends {
                said["sale"]["end_date"] = at(days).into();
            }
        }
        site = std::mem::take(&mut site).game(&key, said);
    };
    add("Tidewater", 100, "linux", Some((100, Some(5))), &["Puzzle"]);
    add("Windmill", 100, "windows", Some((100, Some(2))), &[]);
    add("Half", 50, "linux", Some((50, Some(5))), &[]);
    add("Nearly", 90, "linux", Some((90, Some(5))), &[]);
    add(odd, 100, "linux", Some((100, Some(5))), &[]);
    add("Endless", 100, "linux", Some((100, None)), &[]);
    add("Ended", 100, "linux", Some((100, Some(-3))), &[]);
    add("Raised", 100, "linux", None, &[]);
    add("Orchard", 100, "osx", Some((100, Some(5))), &[]);
    add("Reef", 100, "linux", Some((100, Some(5))), &[]);
    add("Night", 100, "linux", Some((100, Some(5))), &["Adult"]);
    let site = site.with("https://itch.io/games/on-sale.xml", feed(&lines));
    let (source, site) = itch(site, &linux());
    let reef = ItchGame { key: "glasswing/reef".into(), id: 8, title: "Reef".into(), ..Default::default() };
    source.mine.write().unwrap().owned = vec![reef];
    let given = source.giveaways(10);
    let names: Vec<&str> = given.iter().map(|one| one.app.name.as_str()).collect();
    assert_eq!(names, ["Tidewater", "Windmill", "Night"], "not half of it, not for good, not over, not one of theirs");
    let first = &given[0];
    assert_eq!(first.app.price.as_deref(), Some("Free"));
    assert_eq!(first.app.discount, Some(Discount { percent: 100, was: "$4.99".into() }));
    assert_eq!(first.until, moment(&at(5)));
    assert_eq!(source.giveaways(1).len(), 1);
    let asked = site.asked.lock().unwrap().clone();
    for other in ["half", "nearly"] {
        assert!(!asked.iter().any(|address| address.contains(other)), "nothing is asked of {other}");
    }

    // By way of the catalog, what is for adults is left out as everywhere.
    let sources: Vec<Arc<dyn Source>> = vec![Arc::new(source)];
    let catalog = crate::Catalog::with_sources(linux(), site, sources, Default::default());
    let given: Vec<String> = catalog.giveaways(10).into_iter().map(|one| one.app.id.to_string()).collect();
    assert_eq!(given, ["itch:glasswing/tidewater", "itch:glasswing/windmill"]);
}

/// What is popular comes first in that list, so what is given away may be on a later page.
#[test]
fn a_giveaway_further_down_the_list_is_found() {
    let end = crate::model::date_from_unix(crate::library::now_unix() as i64 + 5 * 86_400);
    let small = |at: usize| {
        let more = format!("<discountpercent>20</discountpercent><fullPrice>$4.99</fullPrice>{}", on("linux"));
        item(&format!("stranger/game-{at}"), &format!("Game {at}"), "$3.99", "", &more)
    };
    let first: Vec<String> = (0..PAGE).map(small).collect();
    let more = format!("<discountpercent>100</discountpercent><fullPrice>$4.99</fullPrice>{}", on("linux"));
    let second = [item("glasswing/tidewater", "Tidewater", "$0.00", "", &more)];
    let mut said = data(7, "Tidewater", Some("$0.00"), &[]);
    said["original_price"] = "$4.99".into();
    said["sale"] = serde_json::json!({ "id": 5, "rate": 100, "end_date": format!("{end} 18:00:00") });
    let site = Site::default()
        .with("https://itch.io/games/on-sale.xml", feed(&first))
        .with("https://itch.io/games/on-sale.xml?page=2", feed(&second))
        .game("glasswing/tidewater", said);
    let (source, site) = itch(site, &linux());
    let given: Vec<String> = source.giveaways(10).into_iter().map(|one| one.app.name).collect();
    assert_eq!(given, ["Tidewater"]);
    let asked = site.asked.lock().unwrap();
    assert!(!asked.iter().any(|address| address.ends_with("page=3")), "a short page is the last: {asked:?}");
}

/// Of a game the account owns, only a page that is gone is no hindrance: where itch.io is busy,
/// nothing is made up about the game.
#[test]
fn a_busy_itch_io_is_not_a_page_that_is_gone() {
    struct Answers(fn() -> Error);
    impl Http for Answers {
        fn get(&self, _: &str) -> Result<String> {
            Err((self.0)())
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
    let asked = |answer: fn() -> Error| {
        let source = Itch::new(Arc::new(Answers(answer)), &linux());
        let reef = ItchGame {
            key: "glasswing/reef".into(),
            id: 9,
            title: "Reef".into(),
            kind: "game".into(),
            ..Default::default()
        };
        *source.mine.write().unwrap() = Mine { owned: vec![reef], files: None };
        source.summary("glasswing/reef").map(|app| app.adult)
    };
    for gone in [
        (|| Error::NotFound(String::new())) as fn() -> Error,
        || Error::Status { code: 404, url: String::new() },
        || Error::Status { code: 410, url: String::new() },
    ] {
        assert!(asked(gone).unwrap(), "what nobody can say is for adults");
    }
    for busy in [
        (|| Error::Network(String::new())) as fn() -> Error,
        || Error::Status { code: 503, url: String::new() },
        || Error::RateLimited { source: "itch.io", hint: String::new() },
    ] {
        assert!(asked(busy).is_err());
    }
}
