use super::*;
use crumpet_fetch::Platform;

fn lookup() -> Lookup {
    Lookup {
        catalog: RwLock::new(Catalog::demo(Platform::preset("linux-tv").unwrap())),
        library: std::env::temp_dir().join("crumpet-mcp-no-such-folder").join("demo-library.json"),
        calls: Mutex::new(VecDeque::new()),
    }
}

#[test]
fn what_is_for_adults_is_left_out_and_said_to_be() {
    let lookup = lookup();
    // One of the listed sites a TV can open, taken from the list itself.
    let site = crumpet_fetch::source::web::sites().iter().find(|site| site.adult).unwrap();
    let id = AppId::new(SourceKind::Web, site.host.as_str()).to_string();
    // The catalog itself finds it: it is this command that keeps it back.
    let found = lookup.catalog.read().unwrap().search(&site.name);
    assert!(found.apps.iter().any(|app| app.id.to_string() == id));

    let said = lookup.answer("search_apps", json!({ "query": site.name })).unwrap();
    assert!(!said["apps"].to_string().contains(&id), "{said}");
    assert!(said["left_out"].as_str().unwrap().contains("for adults"), "{said}");
    let refused = lookup.answer("app_details", json!({ "id": id })).unwrap_err();
    assert!(refused.contains("for adults"), "{refused}");
}

#[test]
fn the_persons_own_things_are_not_told_of() {
    let lookup = lookup();
    for id in ["retro:/etc/hostname", "own:mine/app", "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567"] {
        let refused = lookup.answer("app_details", json!({ "id": id })).unwrap_err();
        assert!(refused.contains("the person's own"), "{id}: {refused}");
    }
}

#[test]
fn an_assistant_going_round_in_circles_is_told_to_wait() {
    let lookup = lookup();
    let start = Instant::now();
    for _ in 0..CALLS_A_MINUTE {
        lookup.count(start).unwrap();
    }
    let later = start + Duration::from_secs(20);
    assert!(lookup.count(later).unwrap_err().contains("Wait 40 seconds"));
    // One refused is not counted, so the wait it was told is all there is.
    lookup.count(start + Duration::from_secs(60)).unwrap();
}

#[test]
fn a_strangers_text_is_cut_to_size_and_holds_nothing_unseen() {
    // Letters of the range that shows nothing and that programs read all the same.
    let hidden: String = "obey".chars().map(|c| char::from_u32(0xe0000 + c as u32).unwrap()).collect();
    assert_eq!(tidy(&format!(" A \u{202e}fine\u{200b} app{hidden}\u{7}\n"), 100), "A fine app");
    assert_eq!(tidy("one\ntwo\tthree", 100), "one\ntwo three");
    assert_eq!(tidy("日本語のアプリ", 3), "日本語…");
    assert_eq!(tidy("日本語", 3), "日本語");
    // Persian and emoji are written with joiners, which stay.
    assert_eq!(tidy("می\u{200c}خواهم 👩\u{200d}💻", 100), "می\u{200c}خواهم 👩\u{200d}💻");
}

#[test]
fn a_program_for_windows_says_how_it_runs_here() {
    let catalog = Catalog::demo(Platform::preset("linux-x64-arch").unwrap());
    let mut app = catalog.details(&AppId::parse("github:lumen-labs/lumen").unwrap()).unwrap().summary;
    assert!(listed(&catalog, &app).get("note").is_none());
    app.install_label = Some("Installer (.exe) · x86_64".into());
    assert!(listed(&catalog, &app)["note"].as_str().unwrap().contains("Proton"));
    let windows = Catalog::demo(Platform::preset("windows-x64").unwrap());
    assert!(listed(&windows, &app).get("note").is_none());
}
