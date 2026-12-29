use super::*;

/// The list as it is today, fetched beforehand (see Scoop's test of the kind).
#[test]
#[ignore = "needs the list, fetched beforehand"]
fn the_real_list_of_appimagehub_is_read() {
    let folder = std::path::PathBuf::from(std::env::var("CRUMPET_LISTS").expect("CRUMPET_LISTS"));
    let all = read("", &folder.join("feed.json")).unwrap();
    println!("{}, {} of no project", all.len(), all.iter().filter(|e| e.project.is_empty()).count());
    all.iter().step_by(900).for_each(|entry| println!("{entry:?}"));
    assert!(all.len() > 1_000);
}

fn item(json: serde_json::Value) -> Option<Entry> {
    serde_json::from_value::<Item>(json).unwrap().kept()
}

/// As the list writes them, with nothing where it has nothing.
#[test]
fn an_entry_leads_to_its_project() {
    let lamps = item(serde_json::json!({
        "name": "My_Lamps", "description": "<p>Switches\nlamps</p>", "categories": ["Utility;Qt"],
        "authors": [{"name": "ann", "url": "https://github.com/ann"}], "license": "MIT",
        "links": [{"type": "GitHub", "url": "ann/lamps"}, {"type": "Download", "url": "https://github.com/ann/lamps/releases"}],
        "icons": ["My_Lamps/icons/64x64/my lamps.png"], "screenshots": ["My_Lamps/shot.png", "https://elsewhere.example/x.png"],
    }))
    .unwrap();
    assert_eq!(lamps.project, "https://github.com/ann/lamps");
    let app = lamps.summary();
    assert_eq!((app.name.as_str(), app.summary.as_str()), ("My Lamps", "Switches lamps"));
    assert_eq!(
        app.icon_url.as_deref(),
        Some("https://appimage.github.io/database/My_Lamps/icons/64x64/my%20lamps.png")
    );
    assert_eq!(app.categories, ["utilities"]);
    // Only pictures the list has itself.
    assert_eq!(lamps.pictures, ["https://appimage.github.io/database/My_Lamps/shot.png"]);

    // Most say the project's name and nothing else.
    let named = item(serde_json::json!({"name": "Lamps", "links": [{"type": "GitHub", "url": "ann/lamps"}]}));
    assert_eq!(named.unwrap().project, "https://github.com/ann/lamps");
    let nothing = serde_json::json!({"name": "Bare", "categories": [null], "authors": null, "license": null, "links": null, "icons": null, "screenshots": null});
    assert!(item(nothing).is_none(), "there is nothing to fetch");
}

#[test]
fn a_file_on_its_makers_own_site_is_taken_only_as_it_is() {
    let at = |url: &str| item(serde_json::json!({"name": "Lamps", "links": [{"type": "Download", "url": url}]}));
    assert_eq!(
        at("https://lamps.example/Lamps.AppImage?from=list").unwrap().file,
        "https://lamps.example/Lamps.AppImage?from=list"
    );
    for not in
        ["http://lamps.example/Lamps.AppImage", "https://lamps.example/download", "https://lamps.example/Lamps.zip"]
    {
        assert!(at(not).is_none(), "{not}");
    }
    assert!(item(serde_json::json!({"name": "../x", "links": [{"type": "GitHub", "url": "ann/lamps"}]})).is_none());
}
