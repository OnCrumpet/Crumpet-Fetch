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
        "https://127.1/x.json",
        "https://0x7f.0.0.1/x.json",
        "https://[::ffff:192.168.1.1]/x.json",
        "https://nas.home.arpa/x.json",
        "https://api.github.com/x.json",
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
    // An Android repository's link names its key in its own way, and it is held to it.
    let android = |more: &str| {
        let text =
            plugin(&format!(r#","key":"{key}""#)).replace("apps.json", &format!("https://a.example/fdroid/repo{more}"));
        read(&text, AT, &arch()).ok().map(|read| read.address)
    };
    let link = crate::fdroid::link::parse(&android("").unwrap()).unwrap();
    assert_eq!((link.address.as_str(), link.fingerprint), ("https://a.example/fdroid/repo", Some(key.clone())));
    assert_eq!(android(&format!("?fingerprint={}", "b".repeat(64))), None, "two keys");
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
    // Nor letters that only look like others.
    for name in ["Fl\u{430}thub", "FIathub", "Flat\u{3164}hub", "\u{421}rumpet Market", "ＧｉｔＨｕｂ"] {
        assert_eq!(why(&plugin("").replace("Ada's tools", name)), FALSE_NAME, "{name}");
    }
    let named = |name: &str| read(&plugin("").replace("Ada's tools", name), AT, &arch()).ok().unwrap().name;
    assert_eq!(named("فروشگاه\u{200c}ها"), "فروشگاه\u{200c}ها", "what a script needs stays");
    assert_eq!(named(&"long ".repeat(40)).chars().count(), 59);
}

#[test]
fn reported_ones_are_found_by_name_or_by_owner() {
    let list = r#"{"format":1,"plugins":[{"id":"Lee/Quick","why":"harmful"},{"id":"kai/*","why":"new word"},{"why":"rights"}]}"#;
    let reported = Reported::read(list).unwrap();
    assert_eq!(reported.why("lee/quick"), Some("It was reported for harmful apps."));
    assert_eq!(reported.why("Kai/anything"), Some("It was reported."));
    assert_eq!(reported.why("lee/other"), None);
    for no_list in ["nonsense", r#"{"message":"oops"}"#, "[]", r#"{"plugins":"none"}"#] {
        assert_eq!(Reported::read(no_list), None, "{no_list}");
    }
    assert_eq!(Reported::read(r#"{"plugins":[]}"#), Some(Reported::default()));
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

/// By its address, too, nobody is given a plugin as if it had been looked up when it
/// could not be.
#[test]
fn a_plugin_given_by_its_address_is_looked_up_as_well() {
    let repo = r#"{"name":"tools","full_name":"Ada/tools","owner":{"login":"Ada"}}"#;
    let at = format!("{}/repos/ada/tools", crate::http::github_api().trim_end_matches('/'));
    let file = AT.replace("ada/", "Ada/");
    let with = |list: Option<&str>| -> Arc<dyn Http> {
        let mut pages = HashMap::from([(at.clone(), repo.to_string()), (file.clone(), plugin(""))]);
        pages.extend(list.map(|list| (REPORTED.to_string(), list.to_string())));
        Arc::new(Web(pages))
    };
    let risks = |plugin: &Plugin| {
        let added = own::Added { name: "Tools".into(), url: plugin.address.clone(), ..Default::default() };
        look(plugin, offer_of(added), Seen::default(), "Arch Linux", 0).risks
    };
    let unsure = |facts: &[Fact]| facts.iter().any(|fact| fact.text.contains("couldn't check whether"));
    let looked_up = in_repository(&with(Some(r#"{"plugins":[]}"#)), "ada/tools", &arch()).unwrap();
    assert!(!looked_up.unchecked && !unsure(&risks(&looked_up)));
    for unread in [None, Some(r#"{"message":"oops"}"#)] {
        let plugin = in_repository(&with(unread), "ada/tools", &arch()).unwrap();
        assert!(plugin.unchecked && unsure(&risks(&plugin)));
        assert!(unsure(&look_at_theme(&plugin, 0).1));
    }
    let listed = with(Some(r#"{"plugins":[{"id":"ada/tools","why":"harmful"}]}"#));
    assert_eq!(in_repository(&listed, "ada/tools", &arch()).unwrap_err().told("").summary, HARMFUL);
    // The address of its list is no way round.
    for address in [
        "https://raw.githubusercontent.com/Ada/Tools/HEAD/apps.json",
        "raw.githubusercontent.com/ada/tools/main/apps.json",
        "https://github.com/ada/tools/raw/main/apps.json",
        "https://ada.github.io/tools/apps.json",
    ] {
        let said = crate::stores::Have::default();
        let mut catalog = crate::Catalog::with_sources(arch(), listed.clone(), Vec::new(), crate::demo::index());
        assert_eq!(catalog.look_at_store(address, &said).unwrap_err().told("").summary, HARMFUL, "{address}");
        catalog = crate::Catalog::with_sources(arch(), with(None), Vec::new(), crate::demo::index());
        assert_ne!(catalog.look_at_store(address, &said).unwrap_err().told("").summary, HARMFUL);
    }
    let raw = "https://raw.githubusercontent.com/ada/other/HEAD/apps.json";
    assert!(!not_reported(listed.as_ref(), raw).unwrap());
    assert!(!not_reported(listed.as_ref(), "https://example.org/ada/tools").unwrap());
    // Where nobody could look, that is said, and only of what the list is about.
    assert!(not_reported(with(None).as_ref(), raw).unwrap());
    assert!(!not_reported(with(None).as_ref(), "https://example.org/ada/tools").unwrap());
}

/// One address written in several ways is one address.
#[test]
fn a_reported_repository_is_known_however_its_address_is_written() {
    let list = r#"{"plugins":[{"id":"ada/tools","why":"harmful"},{"id":"eve/eve.github.io","why":"pretends"}]}"#;
    let web: Arc<dyn Http> = Arc::new(Web([(REPORTED.to_string(), list.to_string())].into()));
    for address in [
        "https://raw.githubusercontent.com:443/ada/tools/HEAD/l.json",
        "https://raw.githubusercontent.com./ada/tools/HEAD/l.json",
        "https://raw.githubusercontent.com/%61da/tool%73/HEAD/l.json",
        "https://raw.githubusercontent.com/x/../ada/./tools/HEAD/l.json",
        "https://raw.githubusercontent.com/x/%2e%2e/ada//tools/HEAD/l.json",
        "https://github.com/ada/tools.git",
        "https://ADA.github.io:443/tools/",
        "https://ada.github.io/tool%73",
        "https://eve.github.io/apps/l.json",
    ] {
        assert!(not_reported(web.as_ref(), address).is_err(), "{address}");
    }
    for address in ["https://ada.github.io/other/l.json", "https://github.com/ada", "https://github.io/ada/tools"] {
        assert!(!not_reported(web.as_ref(), address).unwrap(), "{address}");
    }
    // Whatever is typed around it.
    let raw = "raw.githubusercontent.com/ada/tools/HEAD/l.json";
    let arch = crate::Catalog::with_sources(arch(), web.clone(), Vec::new(), crate::demo::index());
    for typed in [format!("flatpak+{raw}"), format!("{raw}#a://b"), format!(" https://{raw}?x#y")] {
        assert_eq!(arch.look_at_store(&typed, &Default::default()).unwrap_err().told("").summary, HARMFUL, "{typed}");
    }
    // Neither as an Android repository, whichever way it is added.
    let link = "https://ada.github.io/tools/fdroid/repo?fingerprint=".to_string() + &"ab".repeat(32);
    let catalog = crate::Catalog::with_sources(
        Platform::preset("android-arm64").unwrap(),
        web.clone(),
        Vec::new(),
        crate::demo::index(),
    );
    assert_eq!(catalog.look_at_repository(&link).unwrap_err().told("").summary, HARMFUL);
    assert_eq!(catalog.look_at_store(&link, &Default::default()).unwrap_err().told("").summary, HARMFUL);
}

/// What was looked at says itself whether it could be looked up.
#[test]
fn a_store_on_github_says_when_nobody_could_look_it_up() {
    let list =
        r#"{"name":"Tools","apps":[{"id":"g","name":"G","releases":[{"version":"1","files":[{"url":"g.zip"}]}]}]}"#;
    let at = "https://raw.githubusercontent.com/ada/other/HEAD/apps.json";
    for (reported, unchecked) in [(None, true), (Some(r#"{"plugins":[]}"#), false)] {
        let mut pages = HashMap::from([(at.to_string(), list.to_string())]);
        pages.extend(reported.map(|list| (REPORTED.to_string(), list.to_string())));
        let catalog = crate::Catalog::with_sources(arch(), Arc::new(Web(pages)), Vec::new(), crate::demo::index());
        assert_eq!(catalog.look_at_store(at, &Default::default()).unwrap().unchecked, unchecked);
    }
}

/// One whose file could not be fetched just now is not said to have none.
#[test]
fn a_file_that_cannot_be_fetched_now_is_not_called_missing() {
    struct Down;
    impl Http for Down {
        fn get(&self, _: &str) -> Result<String> {
            Err(Error::Network("No connection to raw.githubusercontent.com.".into()))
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
    let repo: Repo =
        serde_json::from_str(r#"{"name":"tools","full_name":"ada/tools","owner":{"login":"ada"}}"#).unwrap();
    let why = repo.plugin(&Down, &arch()).unwrap_err().why;
    assert!(why != UNREADABLE && why.contains("connection"), "{why}");
}

#[test]
fn every_website_is_counted_and_a_second_of_one_name_says_whose_it_is() {
    let hosts: Vec<String> = (0..25).map(|n| format!("w{n:02}.example")).collect();
    let said = of_recipes(&own::Recipes { hosts: hosts.clone(), left_out: Vec::new() })[0].text.clone();
    assert!(said.starts_with("Its apps are downloaded from 25 websites, among them w00.example, "), "{said}");
    let few = of_recipes(&own::Recipes { hosts: hosts[..20].to_vec(), left_out: Vec::new() })[0].text.clone();
    assert!(few.starts_with("Its apps are downloaded from w00.example, ") && few.contains("w19.example"));

    let tools = own::Added { name: "Tools".into(), url: "https://a.example/x".into(), ..Default::default() };
    let have = crate::stores::Have { lists: vec![tools], ..Default::default() };
    assert_eq!(crate::stores::name_from("Tools", "ada", &have), "ada Tools");
}

#[test]
fn whoever_writes_one_is_told_what_is_wrong() {
    assert_eq!(problems(&plugin("")), [""; 0]);
    assert_eq!(problems(&plugin(r#","systems":["windows"]"#)), [""; 0]);
    assert!(problems(&plugin(r#","systems":["win"]"#))[0].contains("no system"));
    assert_eq!(problems(&plugin("").replace("apps.json", "")), [NO_SOURCE]);
    assert!(problems("{").len() == 1);
    for (written, said) in [
        (plugin(r#","systems":"linux""#), "has to be a list"),
        (plugin(r#","systems":null"#), "has to be a list"),
        (plugin("").replace("Ada's tools", &"x".repeat(61)), "its name is longer than 60"),
        (plugin("").replace("For the bench", &"x".repeat(301)), "its summary is longer than 300"),
        (plugin("").replace("For the bench", ""), "no summary"),
        (plugin("").replace(r#""format":1,"#, ""), "no \"format\""),
    ] {
        let found = problems(&written);
        assert!(found.len() == 1 && found[0].contains(said), "{said}: {found:?}");
    }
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
    // A second one of that name says whose it is.
    let Accepted::List(first) = makers.offer.accepted.clone() else { panic!("a list") };
    let have = Have { lists: vec![own::Added { url: "https://a.example/x".into(), ..first }], ..Default::default() };
    let second = catalog.look_at_plugin(&makers.plugin, &have).unwrap();
    assert_eq!(second.offer.name, format!("{} Small makers", makers.plugin.by));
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
    assert!(said("Firefox is left out: Crumpet Market already has a recipe"));
    // It says what it is, or isn't added.
    let mut lies = sites.plugin.clone();
    lies.kind = Kind::Source;
    assert!(catalog.look_at_plugin(&lies, &Have::default()).is_err());
    assert_eq!(sites.sites, ["lantern.example", "thimble.example"]);
    assert!(sites.risks.iter().any(|fact| fact.text.contains("aren't sandboxed")));
    assert!(sites.risks.iter().any(|fact| fact.text.starts_with(&format!("Only {} decides", sites.plugin.by))));
    let Accepted::List(added) = sites.offer.accepted else { panic!("a list") };
    assert_eq!(added.plugin, Some(Kind::Recipes));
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

fn offer_of(added: own::Added) -> Offer {
    Offer {
        kind: crate::stores::LIST,
        name: added.name.clone(),
        about: String::new(),
        by: "a.example".into(),
        address: added.url.clone(),
        fingerprint: None,
        apps: Some(1),
        warning: String::new(),
        detail: String::new(),
        unchecked: false,
        accepted: Accepted::List(added),
    }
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
        unchecked: false,
    };
    let added = own::Added { name: "Tools".into(), url: "https://a.example/a.json".into(), ..Default::default() };
    let offer = offer_of(added);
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
