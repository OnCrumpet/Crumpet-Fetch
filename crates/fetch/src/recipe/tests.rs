use super::*;
use crate::error::{Error, Result};
use std::collections::HashMap;

/// A made-up web: each address answers with what the test gave it, and an address
/// under "redirects" leads where the test says.
#[derive(Default)]
pub(crate) struct Web {
    pub pages: HashMap<&'static str, &'static str>,
    pub redirects: HashMap<&'static str, &'static str>,
}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        self.pages.get(url).map(|body| body.to_string()).ok_or_else(|| Error::NotFound(format!("nothing at {url}")))
    }
    fn lands_at(&self, url: &str) -> Result<String> {
        self.redirects.get(url).map(|to| to.to_string()).ok_or_else(|| Error::NotFound(format!("nothing at {url}")))
    }
    fn download(&self, _: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

pub(crate) const TIDE: &str = r#"{
  "id": "tide", "name": "Tide", "summary": "Charts of the sea", "author": "Tide Works",
  "homepage": "https://tide.example/", "hosts": ["tide.example"],
  "version": { "page": "https://tide.example/download", "find": "Version ([0-9.]+) is out" },
  "files": [
    { "url": "https://cdn.tide.example/{version}/tide-{version}-x86_64.AppImage",
      "sha256": { "page": "https://tide.example/sums/{version}.txt", "find": "([0-9a-fA-F]{64})  tide-{version}-x86_64.AppImage" } },
    { "url": { "page": "https://tide.example/download", "find": "href=\"([^\"]+\\.dmg[^\"]*)\"" } },
    { "name": "tide_{version}_amd64.deb", "url": { "redirect": "https://tide.example/latest/deb" } },
    { "url": { "json": "https://tide.example/api/latest", "at": "files.1.url" } }
  ] }"#;

pub(crate) fn tide_web() -> Web {
    Web {
        pages: HashMap::from([
            (
                "https://tide.example/download",
                r#"<p>Version 3.2.1 is out</p> <a href="/files/Tide-3.2.1.dmg?a=1&amp;b=2">Mac</a>"#,
            ),
            (
                "https://tide.example/sums/3.2.1.txt",
                "ABCDEFabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123  tide-3.2.1-x86_64.AppImage\n",
            ),
            (
                "https://tide.example/api/latest",
                r#"{ "files": [ { "url": "no" }, { "url": "https://tide.example/win/tide-3.2.1-setup.exe" } ] }"#,
            ),
        ]),
        redirects: HashMap::from([("https://tide.example/latest/deb", "https://cdn.tide.example/get?id=77")]),
    }
}

fn tide() -> Recipe {
    serde_json::from_str(TIDE).unwrap()
}

#[test]
fn a_recipe_finds_the_version_and_each_file_in_the_three_ways_it_can_look() {
    let recipe = tide();
    assert_eq!(recipe.problem(), None);
    let found = recipe.run(&tide_web()).unwrap();
    assert_eq!(found.version, "3.2.1");
    assert_eq!(found.missing, Vec::<String>::new());
    let files: Vec<(&str, &str)> = found.files.iter().map(|file| (file.name.as_str(), file.url.as_str())).collect();
    assert_eq!(
        files,
        [
            // Written out, with the version put in.
            ("tide-3.2.1-x86_64.AppImage", "https://cdn.tide.example/3.2.1/tide-3.2.1-x86_64.AppImage"),
            // Found in a page: made whole against the page, and "&amp;" read as HTML.
            ("Tide-3.2.1.dmg", "https://tide.example/files/Tide-3.2.1.dmg?a=1&b=2"),
            // Where a "latest" link leads, under the name the recipe gives.
            ("tide_3.2.1_amd64.deb", "https://cdn.tide.example/get?id=77"),
            // Picked out of a JSON answer.
            ("tide-3.2.1-setup.exe", "https://tide.example/win/tide-3.2.1-setup.exe"),
        ]
    );
    assert_eq!(
        found.files[0].sha256.as_deref(),
        Some("abcdefabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123"),
        "the maker's checksum, in lower case"
    );
    assert_eq!(found.files[1].sha256, None);
}

#[test]
fn a_recipe_cannot_read_or_download_from_a_host_it_does_not_name() {
    // Written to fetch from elsewhere: refused before anything is asked.
    for (what, change) in [
        ("another host", r#""https://cdn.tide.example/{version}/"#),
        ("plain http", r#""https://tide.example/download", "find": "Version"#),
        ("a name before the host", r#""https://tide.example/api/latest""#),
    ] {
        let to = match what {
            "another host" => r#""https://evil.example/{version}/"#,
            "plain http" => r#""http://tide.example/download", "find": "Version"#,
            _ => r#""https://tide.example@evil.example/api/latest""#,
        };
        let recipe: Recipe = serde_json::from_str(&TIDE.replacen(change, to, 1)).unwrap();
        assert!(recipe.problem().is_some(), "{what}");
        assert!(recipe.run(&tide_web()).is_err(), "{what}");
    }
    // A host that only ends the same way is another host.
    assert!(!tide().allows("https://nottide.example/x") && tide().allows("https://a.b.tide.example/x"));

    // Written properly, but the maker's page now links somewhere else: that file is
    // left out and said to be missing, and the rest still count.
    let mut web = tide_web();
    web.pages
        .insert("https://tide.example/download", r#"Version 3.2.1 is out <a href="https://evil.example/Tide.dmg">"#);
    web.redirects.insert("https://tide.example/latest/deb", "https://evil.example/tide.deb");
    let found = tide().run(&web).unwrap();
    assert_eq!(found.files.len(), 2);
    assert!(found.files.iter().all(|file| !file.url.contains("evil")));
    assert_eq!(found.missing.len(), 2);
    assert!(found.missing[0].contains("not one of the recipe's hosts"), "{}", found.missing[0]);
}

#[test]
fn a_website_that_changed_is_said_plainly() {
    let mut web = tide_web();
    web.pages.insert("https://tide.example/download", "<p>Now on the app shop only</p>");
    let said = tide().run(&web).unwrap_err();
    assert!(said.starts_with("version: nothing at https://tide.example/download matches"), "{said}");

    // What is found must look like a version: it goes into addresses and file names.
    web.pages.insert("https://tide.example/download", "Version ../../etc is out");
    let loose = TIDE.replace("Version ([0-9.]+) is out", "Version (.+) is out");
    let recipe: Recipe = serde_json::from_str(&loose).unwrap();
    assert!(recipe.run(&web).unwrap_err().contains("is not a version"));

    // A checksum that is not one loses the file, not the whole app.
    let mut web = tide_web();
    web.pages.insert("https://tide.example/sums/3.2.1.txt", "see our forum");
    let found = tide().run(&web).unwrap();
    assert_eq!((found.files.len(), found.missing.len()), (3, 1));
}

#[test]
fn what_is_wrong_with_a_recipe_is_said_without_fetching_anything() {
    let wrong = |change: &str, to: &str| -> String {
        assert!(TIDE.contains(change), "{change}");
        serde_json::from_str::<Recipe>(&TIDE.replacen(change, to, 1)).unwrap().problem().unwrap_or_default()
    };
    assert!(wrong(r#""id": "tide""#, r#""id": "Tide App""#).contains("id"));
    assert!(wrong(r#"["tide.example"]"#, r#"["example"]"#).contains("not a host name"));
    assert!(wrong(r#"["tide.example"]"#, "[]").contains("hosts"));
    assert!(wrong("Version ([0-9.]+) is out", "Version [0-9.]+ is out").contains("group in brackets"));
    assert!(wrong("Version ([0-9.]+) is out", "Version ([0-9.+ is out").contains("regular expression"));
    assert!(wrong(r#""at": "files.1.url""#, r#""find": "(x)""#).contains("needs \"at\""));
    assert!(wrong(r#""name": "tide_{version}_amd64.deb""#, r#""name": "../tide.deb""#).contains("plain file name"));
    assert!(wrong(r#""id": "tide""#, r#""id": "tide", "format": 3"#).contains("form 3"));
    // A torrent in a recipe an older Crumpet Market would read is refused: that Crumpet Market would
    // take the torrent for a program. In form 2, which it leaves out, it is fine.
    let with_torrent = r#""name": "tide_{version}_amd64.deb.torrent""#;
    assert!(wrong(r#""name": "tide_{version}_amd64.deb""#, with_torrent).contains("must say \"format\": 2"));
    let in_form_two = TIDE.replacen(r#""name": "tide_{version}_amd64.deb""#, with_torrent, 1).replacen(
        r#""id": "tide""#,
        r#""id": "tide", "format": 2"#,
        1,
    );
    assert_eq!(serde_json::from_str::<Recipe>(&in_form_two).unwrap().problem(), None);
    // A lookup with a word this Crumpet Market does not know is not a recipe at all, so that a
    // step added later is never quietly skipped.
    assert!(
        serde_json::from_str::<Recipe>(&TIDE.replace(r#""at": "files.1.url""#, r#""at": "a", "run": "rm""#)).is_err()
    );
}

#[test]
fn a_published_list_keeps_what_this_bilby_can_read_and_drops_the_rest() {
    let newer = TIDE.replacen(r#""id": "tide""#, r#""id": "newer", "format": 99, "steps": []"#, 1);
    let list = format!(r#"{{ "format": 1, "recipes": [ {TIDE}, {newer}, {{ "id": "broken" }}, {TIDE} ] }}"#);
    let read = shelf(&list).unwrap();
    assert_eq!(
        read.iter().map(|recipe| recipe.id.as_str()).collect::<Vec<_>>(),
        ["tide"],
        "once, and only the good one"
    );
    assert!(shelf("<html>Not found</html>").is_none());
    // What is written out is read back the same.
    assert_eq!(shelf(&as_shelf(&read)).unwrap(), read);
    // Written in the list's form of now; the form older copies read is put together
    // where the lists are published, and is still read here (see `published`).
    assert!(as_shelf(&read).starts_with("{\n  \"format\": 2,"));
    // The list that comes with Crumpet Market is all usable, and each id is there once.
    let bundled = bundled();
    let raw: Shelf = serde_json::from_str(include_str!("../../data/recipes.json")).unwrap();
    assert_eq!(bundled.len(), raw.recipes.len());
    assert!(!bundled.is_empty());
    // Every recipe in it that offers a torrent is in the form older Bilbys skip.
    let torrents = bundled.iter().filter(|recipe| {
        recipe.files.iter().any(|file| {
            file.name.as_deref().is_some_and(|name| name.ends_with(".torrent"))
                || matches!(&file.url, Where::Fixed(address) if address.ends_with(".torrent"))
        })
    });
    assert!(torrents.clone().count() >= 9 && torrents.clone().all(|recipe| recipe.format == FORMAT_WITH_TORRENTS));
}

#[test]
fn a_folder_of_recipes_is_read_and_a_bad_file_is_named() {
    let folder = std::env::temp_dir().join(format!("bilby-recipes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("tide.json"), TIDE).unwrap();
    std::fs::write(folder.join("other-name.json"), TIDE).unwrap();
    std::fs::write(folder.join("notes.txt"), "not a recipe").unwrap();
    let (good, bad) = read_folder(&folder);
    assert_eq!(good.len(), 1);
    assert_eq!(bad.len(), 1);
    assert!(bad[0].1.contains("tide.json"), "{}", bad[0].1);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_page_that_lists_every_release_gives_the_newest() {
    let listing = r#"<a href="kelp-9.2.deb">9.2</a> <a href="kelp-10.0.deb">10.0</a> <a href="kelp-9.10.deb">9.10</a>"#;
    let mut web = tide_web();
    web.pages.insert("https://tide.example/files/", listing);
    let with = |pick: &str| -> String {
        let text = TIDE.replacen(
            r#"{ "page": "https://tide.example/download", "find": "Version ([0-9.]+) is out" }"#,
            &format!(r#"{{ "page": "https://tide.example/files/", "find": "kelp-([0-9.]+)\\.deb"{pick} }}"#),
            1,
        );
        let recipe: Recipe = serde_json::from_str(&text).unwrap();
        assert_eq!(recipe.problem(), None);
        recipe.look(&web, &recipe.version, None, false).unwrap()
    };
    assert_eq!(with(""), "9.2");
    assert_eq!(with(r#", "pick": "last""#), "9.10");
    // By what the versions mean, not by where they stand or how they spell.
    assert_eq!(with(r#", "pick": "newest""#), "10.0");
    let odd = TIDE.replacen(r#""find": "Version ([0-9.]+) is out""#, r#""find": "(x)", "pick": "best""#, 1);
    assert!(serde_json::from_str::<Recipe>(&odd).unwrap().problem().unwrap().contains("pick"));
}

#[test]
fn a_software_source_a_recipe_names_is_one_of_its_own_hosts() {
    let mut recipe = tide();
    // Carried through to the file it is for, and passed by where it is not given.
    recipe.files[2].adds_source = Some("tide.example".into());
    assert_eq!(recipe.problem(), None);
    let found = recipe.run(&tide_web()).unwrap();
    let deb = found.files.iter().find(|file| file.name.ends_with(".deb")).unwrap();
    assert_eq!(deb.adds_source.as_deref(), Some("tide.example"));
    assert!(found.files.iter().filter(|file| !file.name.ends_with(".deb")).all(|file| file.adds_source.is_none()));
    // Anywhere else, or not plainly a host, it is refused.
    for wrong in ["elsewhere.example", "tide.example/apt", "https://tide.example", "TIDE.example"] {
        recipe.files[2].adds_source = Some(wrong.into());
        assert!(recipe.problem().is_some_and(|problem| problem.contains("software source")), "{wrong}");
    }
}

/// Fields this copy does not know, on the recipe and on a file, are passed by: a
/// newer copy may add something optional without older ones dropping the recipe.
#[test]
fn unknown_optional_fields_are_passed_by() {
    let more = TIDE
        .replacen(r#""id": "tide""#, r#""id": "tide", "rating": 5, "screenshots": ["https://tide.example/a.png"]"#, 1)
        .replacen(
            r#"{ "name": "tide_{version}_amd64.deb","#,
            r#"{ "mirror": "elsewhere", "name": "tide_{version}_amd64.deb","#,
            1,
        );
    assert_ne!(more, TIDE);
    let list = format!(r#"{{ "format": 2, "said": "by a newer copy", "recipes": [ {more} ] }}"#);
    let read = shelf(&list).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0], tide());
}

#[test]
fn copies_of_a_recipe_for_different_versions_stand_side_by_side() {
    let older = TIDE.replacen(r#""name": "Tide""#, r#""fetch": "<0.11.0", "name": "Tide (older)""#, 1);
    let newer = TIDE.replacen(r#""id": "tide""#, r#""id": "tide", "fetch": ">=0.11.0", "format": 3"#, 1);
    let mended = TIDE.replacen(r#""name": "Tide""#, r#""fetch": ">=0.11.0, <0.12.0", "name": "Tide (0.11)""#, 1);
    let list = format!(r#"{{ "format": 2, "recipes": [ {older}, {newer}, {mended} ] }}"#);
    let name =
        |version: &str| listed(&list, version).unwrap().chosen.iter().map(|r| r.name.clone()).collect::<Vec<_>>();
    assert_eq!(name("0.10.1"), ["Tide (older)"]);
    assert_eq!(name("0.11.2"), ["Tide (0.11)"]);
    // For 0.12 there is only the copy in a form this one cannot read: it stays out,
    // and is said to be unreadable, so that the copy that last worked stands.
    let later = listed(&list, "0.12.0").unwrap();
    assert!(later.chosen.is_empty());
    assert_eq!(later.unreadable, ["tide"]);
    // A range that cannot be read is a problem of the recipe's own.
    let odd = TIDE.replacen(r#""id": "tide""#, r#""id": "tide", "fetch": "soon""#, 1);
    assert!(serde_json::from_str::<Recipe>(&odd).unwrap().problem().unwrap().contains("range"));
    // What the checks say of it: the copy in form 3 and the one for 0.11 are both for
    // 0.11, whichever version reads; and 0.11 refuses the one in form 3.
    let said = list_problems(&list, "0.11.0");
    assert_eq!(said.len(), 2, "{said:#?}");
    assert!(said.iter().any(|one| one.contains("refuses it")) && said.iter().any(|one| one.contains("same versions")));
    assert_eq!(list_problems(&list, "0.10.0").len(), 1);
    let apart = format!(r#"{{ "format": 2, "recipes": [ {older}, {mended} ] }}"#);
    assert!(list_problems(&apart, "0.10.0").is_empty() && list_problems(&apart, "0.11.0").is_empty());
}

#[test]
fn another_copy_of_a_recipe_is_named_after_its_id_with_a_word_after_an_at() {
    let dir = std::env::temp_dir().join(format!("crumpet-recipe-names-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, fine) in [
        ("tide.json", true),
        ("tide@0.11.json", true),
        ("tide@.json", false),
        ("tide@a b.json", false),
        ("ebb.json", false),
    ] {
        std::fs::write(dir.join(name), TIDE).unwrap();
        assert_eq!(read_file(&dir.join(name)).is_ok(), fine, "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// What a recipe on somebody else's list may not do, though it is well written.
#[test]
fn a_recipe_from_outside_names_websites_only_and_no_known_app() {
    let mut one = tide();
    assert_eq!(one.left_out(Known::bundled()), None);
    // Its network at home, however it is written, and the place the person is signed in to.
    for host in [
        "192.168.1.1",
        "168.1.1",
        "127.1",
        "router.lan",
        "nas.local",
        "169.254.1.1",
        "a.0x7f",
        "home.arpa",
        "api.github.com",
    ] {
        one.hosts = vec!["tide.example".into(), host.into()];
        assert_eq!(one.left_out(Known::bundled()), Some(LeftOut::Network), "{host}");
    }
    one.hosts = vec!["tide.example".into(), "github.com".into()];
    assert_eq!(one.left_out(Known::bundled()), None);
    // The name, or the id, of an app that has a shared recipe.
    let known = bundled().into_iter().next().unwrap();
    for (id, name) in [("tide", known.name.as_str()), (known.id.as_str(), "Tide")] {
        let mut taken = tide();
        (taken.id, taken.name) = (id.into(), name.into());
        assert_eq!(taken.left_out(Known::bundled()), Some(LeftOut::FalseName));
    }
    assert_eq!(known.left_out(Known::bundled()), Some(LeftOut::FalseName), "whatever its website is");
    one.name = "D\u{456}scord".into();
    assert_eq!(one.left_out(Known::bundled()), Some(LeftOut::FalseName), "or one that looks like it");
    one.version = Where::Fixed(String::new());
    assert_eq!(one.left_out(Known::bundled()), Some(LeftOut::Unreadable));
}

/// Where it asks is looked at as it asks, since a host stands for the names under it.
#[test]
fn a_recipe_from_outside_asks_websites_only() {
    /// Counts what is asked of it.
    #[derive(Default)]
    struct Asked(std::sync::atomic::AtomicUsize);
    impl Http for Asked {
        fn get(&self, _: &str) -> Result<String> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok("Version 7 is out".into())
        }
        fn lands_at(&self, url: &str) -> Result<String> {
            self.get(url).map(|_| url.to_string())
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
    let web = Asked::default();
    let outside = Outside::new(&web);
    for url in [
        "https://api.github.com/user",
        "https://API.github.com/user",
        "https://nas.home.arpa/x",
        "https://home.arpa/x",
        "https://10.0.0.1/",
        "http://tide.example/",
    ] {
        assert!(outside.get(url).is_err() && outside.lands_at(url).is_err(), "{url}");
        assert!(!on_a_website(url), "{url}");
    }
    assert_eq!(web.0.load(std::sync::atomic::Ordering::SeqCst), 0, "refused before it is asked");
    assert!(outside.get("https://tide.example/download").is_ok() && outside.lands_at("https://tide.example/x").is_ok());
    assert!(on_a_website("https://cdn.tide.example/tide.exe"));
    let late = Outside { until: std::time::Instant::now(), ..Outside::new(&web) };
    assert!(late.get("https://tide.example/download").unwrap_err().to_string().contains("too long"));
    assert!(late.lands_at("https://tide.example/download").is_err());
}

#[test]
fn a_list_from_outside_gives_a_reason_for_each_recipe_it_leaves_out() {
    let known = bundled().into_iter().next().unwrap().name;
    let near = TIDE.replacen("\"id\": \"tide\"", "\"id\": \"near\"", 1).replacen(
        "[\"tide.example\"]",
        "[\"tide.example\", \"10.0.0.1\"]",
        1,
    );
    let taken = TIDE.replacen("\"id\": \"tide\"", "\"id\": \"x\"", 1).replacen("\"Tide\"", &format!("\"{known}\""), 1);
    let announced =
        TIDE.replacen("{ \"name\": \"tide_", "{ \"adds_source\": \"apt.tide.example\", \"name\": \"tide_", 1);
    assert_ne!(announced, TIDE);
    let newer = TIDE.replacen("\"id\": \"tide\"", "\"id\": \"later\", \"format\": 9", 1);
    let list =
        format!(r#"{{ "format": 2, "recipes": [ {announced}, {near}, {taken}, {newer}, {{ "name": "Ebb" }} ] }}"#);
    assert!(!is_shelf(r#"{ "apps": [{}], "recipes": [] }"#) && is_shelf(r#"{ "recipes": [] }"#));
    assert!(is_shelf(&list) && !is_shelf(r#"{ "apps": [] }"#));
    let (used, out) = from_outside(&list, Known::bundled()).unwrap();
    assert_eq!(used.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["tide"]);
    // What it says of a software source is not taken from it: the person is asked.
    assert!(used[0].files.iter().all(|file| file.adds_source.is_none()));
    let out: Vec<(&str, LeftOut)> = out.iter().map(|(name, why)| (name.as_str(), *why)).collect();
    assert_eq!(
        out,
        [
            ("later", LeftOut::Unreadable),
            ("Ebb", LeftOut::Unreadable),
            ("Tide", LeftOut::Network),
            (&known, LeftOut::FalseName)
        ]
    );
    assert_eq!(from_outside(r#"{ "format": 9, "recipes": [] }"#, Known::bundled()), None);
    let long = |n: usize| format!(r#"{{ "recipes": [{}] }}"#, vec!["{}"; n].join(","));
    assert!(
        from_outside(&long(MOST), Known::bundled()).is_some()
            && from_outside(&long(MOST + 1), Known::bundled()).is_none()
    );
    let said = crate::source::own::problems(&list, "https://a.example/recipes.json", false);
    assert_eq!(said.len(), 4, "{said:?}");
}
