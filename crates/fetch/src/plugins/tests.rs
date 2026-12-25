use super::*;
use std::collections::HashMap;

struct Web(HashMap<String, String>);
impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        self.0.get(url.split('?').next().unwrap()).cloned().ok_or_else(|| Error::NotFound(url.to_string()))
    }
    fn download(&self, _: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

const AT: &str = "https://raw.githubusercontent.com/ada/tools/HEAD/crumpet-plugin.json";

fn arch() -> Platform {
    Platform::preset("linux-x64-arch").unwrap()
}

fn plugin(more: &str) -> String {
    format!(
        r#"{{"format":1,"type":"source","name":"Ada's tools","summary":"For the bench","source":"apps.json"{more}}}"#
    )
}

fn why(text: &str) -> String {
    read(text, AT, &arch()).map(|read| read.address).unwrap_err().1
}

#[test]
fn a_plugin_names_a_list_beside_it_or_anywhere_over_https() {
    let read_at = |source: &str| {
        let text = plugin("").replace("apps.json", source);
        read(&text, AT, &arch()).map(|read| read.address).ok()
    };
    assert_eq!(read_at("apps.json").as_deref(), Some("https://raw.githubusercontent.com/ada/tools/HEAD/apps.json"));
    assert_eq!(read_at("https://apps.example.org/x.json").as_deref(), Some("https://apps.example.org/x.json"));
    // Nothing on the person's own network, over plain http, or up and out of its folder.
    for bad in [
        "http://apps.example.org/a.json",
        "https://192.168.1.1/admin",
        "https://nas/x",
        "../other/apps.json",
        "",
        "file:///etc/passwd",
        "https://ada@example.org/a.json",
    ] {
        assert_eq!(read_at(bad), None, "{bad}");
    }
    let key = "a".repeat(64);
    let keyed = read(&plugin(&format!(r#","key":"{key}""#)), AT, &arch()).ok().unwrap();
    assert!(keyed.address.ends_with(&format!("apps.json#key={key}")));
    assert_eq!(why(&plugin(r#","key":"short""#)), NO_SOURCE);
}

#[test]
fn what_this_version_or_this_device_cannot_use_is_hidden_with_the_reason() {
    assert_eq!(why("<html>"), UNREADABLE);
    assert_eq!(why("[]"), UNREADABLE);
    assert_eq!(why(r#"{"type":"source"}"#), UNREADABLE);
    assert_eq!(why(&plugin("").replace(r#""format":1"#, r#""format":2"#)), NEWER);
    assert_eq!(why(&plugin(r#","fetch":">=99.0.0""#)), NEWER);
    assert_eq!(why(&plugin("").replace("\"source\",", "\"program\",")), NEWER);
    assert_eq!(why(&plugin(r#","systems":["windows","ios"]"#)), "Its apps are for Windows, iOS, not for this device.");
    assert_eq!(why(&plugin(r#","systems":["toaster"]"#)), NEWER);
    let recipes = read(&plugin("").replace("\"source\",", "\"recipes\","), AT, &arch()).ok().unwrap();
    assert_eq!(recipes.kind, Kind::Recipes);
    assert!(read(&plugin(r#","systems":["Linux"]"#), AT, &arch()).is_ok());
}

#[test]
fn nobody_goes_by_the_name_of_a_source_everybody_knows() {
    for name in ["Flathub", "flat hub", "F-Droid", "Crumpet Market", "STEAM", "Official Crumpet apps"] {
        assert_eq!(why(&plugin("").replace("Ada's tools", name)), FALSE_NAME, "{name}");
    }
    // Letters nobody sees do not get round it, nor turn a card's words about.
    assert_eq!(why(&plugin("").replace("Ada's tools", "Flat\u{200b}hub")), FALSE_NAME);
    let turned = read(&plugin("").replace("Ada's tools", "Ada\u{202e} tools\\n\\nx"), AT, &arch()).ok().unwrap();
    assert_eq!(turned.name, "Ada tools x");
}

#[test]
fn reported_ones_are_found_by_name_or_by_owner() {
    let list = r#"{"format":1,"plugins":[{"id":"Lee/Quick","why":"harmful"},{"id":"kai/*","why":"new word"},{"why":"rights"}]}"#;
    let reported = Reported::read(list).unwrap();
    assert_eq!(reported.why("lee/quick"), Some("It was reported for harmful apps."));
    assert_eq!(reported.why("Kai/anything"), Some("It was reported."));
    assert_eq!(reported.why("lee/other"), None);
    assert_eq!(Reported::read("nonsense"), None);
}

#[test]
fn an_address_of_a_repository_is_told_from_one_inside_it() {
    for (text, id) in [
        ("https://github.com/ada/tools", Some("ada/tools")),
        (" github.com/ada/tools.git ", Some("ada/tools")),
        ("https://www.github.com/ada/tools/?tab=readme", Some("ada/tools")),
        ("https://github.com/ada/tools/releases", None),
        ("https://github.com/ada", None),
        ("https://example.org/ada/tools", None),
    ] {
        assert_eq!(repository(text).as_deref(), id, "{text}");
    }
}

#[test]
fn without_the_list_of_reported_ones_the_rest_is_still_there_and_it_says_so() {
    let found = r#"{"total_count":300,"items":[{"name":"tools","full_name":"ada/tools","owner":{"login":"ada"},"stargazers_count":2,"created_at":"2026-01-02T03:04:05Z","pushed_at":"2026-12-02T03:04:05Z","license":{"spdx_id":"NOASSERTION"}},
        {"name":"gone","full_name":"ada/gone","owner":{"login":"ada"}}]}"#;
    let search = format!("{}/search/repositories", crate::http::github_api().trim_end_matches('/'));
    let web: Arc<dyn Http> = Arc::new(Web([(search, found.to_string()), (AT.to_string(), plugin(""))].into()));
    let all = community(&web, &arch()).unwrap();
    assert!(all.more && !all.reports_read);
    let [one] = &all.plugins[..] else { panic!("{all:?}") };
    assert_eq!((one.by.as_str(), one.updated.as_str(), &one.licence), ("ada", "2026-12-02", &None));
    assert_eq!(all.hidden.iter().map(|hidden| hidden.why.as_str()).collect::<Vec<_>>(), [UNREADABLE]);
}

#[test]
fn whoever_writes_one_is_told_what_is_wrong() {
    assert_eq!(problems(&plugin("")), [""; 0]);
    assert_eq!(problems(&plugin(r#","systems":["windows"]"#)), [""; 0]);
    assert!(problems(&plugin(r#","systems":["win"]"#))[0].contains("no system"));
    assert_eq!(problems(&plugin("").replace("apps.json", "")), [NO_SOURCE]);
    assert!(problems("{").len() == 1);
}

#[cfg(feature = "net")]
#[test]
fn the_demo_has_a_community() {
    use crate::stores::Have;
    let catalog = crate::Catalog::demo(arch());
    let mut all = catalog.community_plugins().unwrap();
    let names = |all: &Community| all.plugins.iter().map(|plugin| plugin.name.clone()).collect::<Vec<_>>();
    assert_eq!(
        names(&all),
        ["Small makers", "Meadow", "Straight from the maker", "Workshop tools", "Plain ink", "Harbor apps"]
    );
    Order::Stars.sort(&mut all.plugins);
    assert_eq!(names(&all)[0], "Harbor apps");
    Order::Name.sort(&mut all.plugins);
    assert_eq!(names(&all)[0], "Harbor apps");
    let why: Vec<(&str, &str)> = all.hidden.iter().map(|hidden| (hidden.name.as_str(), hidden.why.as_str())).collect();
    assert!(why.contains(&("quick-tools", "It was reported for harmful apps.")), "{why:?}");
    assert!(why.contains(&("Sea shanties", NEWER)), "{why:?}");
    assert!(why.contains(&("Pale mist", crate::themes::Refused::HardToRead.why())), "{why:?}");
    assert!(why.contains(&("Pocket apps", "Its apps are for iOS, not for this device.")), "{why:?}");

    // A theme's colours are in its own file: there is nothing more to fetch.
    let ink = all.plugins.iter().find(|plugin| plugin.name == "Plain ink").unwrap();
    assert!(ink.kind == Kind::Theme && ink.theme.is_some() && ink.address.is_empty());
    let (can, know) = look_at_theme(ink, crate::library::now_unix());
    assert!(can[0].text.contains("colours, and nothing else") && know.iter().all(|fact| fact.mark == Mark::Good));
    assert!(catalog.look_at_plugin(ink, &Have::default()).is_err(), "a theme is no store");

    let look = |name: &str| {
        let plugin = all.plugins.iter().find(|plugin| plugin.name == name).unwrap();
        catalog.look_at_plugin(plugin, &Have::default()).unwrap()
    };
    // One of its two apps is for Windows only.
    let makers = look("Small makers");
    assert_eq!((makers.here, makers.offer.apps, makers.offer.name.as_str()), (Some(1), Some(2), "Small makers"));
    assert!(makers.risks.iter().any(|fact| fact.text.contains("isn't signed")));
    let meadow = look("Meadow");
    assert_eq!(meadow.offer.apps, Some(2));
    assert!(meadow.can.iter().any(|fact| fact.text.contains("a search of its own")));
    assert!(meadow.offer.fingerprint.is_some());
    let harbor = look("Harbor apps");
    assert_eq!((harbor.here, harbor.offer.apps), (None, None));
    assert!(harbor.risks.iter().any(|fact| fact.text.starts_with("Sandboxed")));

    // One of its recipes is for Windows only, and one takes a well-known app's name.
    let sites = look("Straight from the maker");
    assert_eq!((sites.here, sites.offer.apps, sites.offer.kind), (Some(1), Some(2), crate::stores::RECIPES));
    let said = |start: &str| sites.risks.iter().any(|fact| fact.text.starts_with(start));
    assert!(said("Its apps are downloaded from lantern.example, thimble.example."), "{:?}", sites.risks);
    assert!(said("Firefox is left out: Crumpet Market already gets"));
    // It says what it is, or isn't added.
    let mut lies = sites.plugin.clone();
    lies.kind = Kind::Source;
    assert!(catalog.look_at_plugin(&lies, &Have::default()).is_err());
    let Accepted::List(added) = sites.offer.accepted else { panic!("a list") };
    let mut with = crate::Catalog::demo(arch());
    with.use_own_sources(vec![added]);
    let lantern = crate::model::AppId::parse("own:straight-from-the-maker/lantern").unwrap();
    let page = with.details(&lantern).unwrap();
    let release = page.release.unwrap();
    assert_eq!((release.version.as_str(), release.options.len()), ("2.1.0", 1));
    assert!(page.summary.links.contains(&("host", "lantern.example".into())));

    assert_eq!(catalog.plugin_in("example-tomas/workshop").unwrap().name, "Workshop tools");
    let refused = catalog.plugin_in("example-lee/quick-tools").unwrap_err().told("");
    assert_eq!(refused.summary, "It was reported for harmful apps.");
}

#[test]
fn a_new_one_says_so() {
    let created = "2026-12-01".to_string();
    let one = Plugin {
        id: "ada/tools".into(),
        kind: Kind::Source,
        name: "Tools".into(),
        about: String::new(),
        by: "ada".into(),
        page: String::new(),
        stars: 9000,
        created,
        updated: String::new(),
        licence: None,
        address: String::new(),
        theme: None,
    };
    let added = own::Added { name: "Tools".into(), url: "https://a.example/a.json".into(), ..Default::default() };
    let offer = Offer {
        kind: crate::stores::LIST,
        name: "Tools".into(),
        about: String::new(),
        by: "a.example".into(),
        address: added.url.clone(),
        fingerprint: None,
        apps: Some(1),
        warning: String::new(),
        detail: String::new(),
        accepted: Accepted::List(added),
    };
    let day = 86_400;
    let said = |now: u64| {
        look(&one, offer.clone(), Seen { here: Some(1), ..Default::default() }, "Arch Linux", now)
            .risks
            .iter()
            .any(|fact| fact.text.contains("less than a month"))
    };
    let first = 1_796_083_200; // 2026-12-01
    assert!(said(first + 5 * day));
    assert!(!said(first + 40 * day));
}
