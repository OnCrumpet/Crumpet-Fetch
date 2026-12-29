use super::*;

/// The registry, with these answers and no others.
struct Registry(Vec<(String, String)>);
impl Http for Registry {
    fn get(&self, url: &str) -> Result<String> {
        let answer = self.0.iter().find(|(at, _)| at == url);
        answer.map(|(_, text)| text.clone()).ok_or_else(|| Error::NotFound(url.to_string()))
    }
    fn download(&self, url: &str, to: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        std::fs::write(to, self.get(url)?)?;
        Ok(String::new())
    }
}

fn family(id: &str, name: &str, kind: &str, licence: &str, status: &str, tags: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "id": id, "family": name, "displayName": null, "status": status, "classifications": [kind],
        "tags": tags, "designer": "Ann", "license": {"id": licence, "url": "https://x.example/"},
    })
}

fn sources() -> serde_json::Value {
    let file = |name: &str, kind: &str, sum: char| serde_json::json!({"sha256": sum.to_string().repeat(64), "filename": name, "size": 10, "type": kind, "fontVersion": "1.20"});
    serde_json::json!({
        "id": "harbor", "family": "Harbor", "license": {"id": "OFL-1.1", "text": "Use it for anything."},
        "sources": [
            file("Harbor[wght].ttf", "variable", 'a'), file("Harbor-Regular.ttf", "static", 'b'),
            file("Harbor-Bold.otf", "static", 'c'), file("../../Harbor-Thin.ttf", "static", 'd'),
            file("readme.txt", "static", 'e'), file("Harbor-Short.ttf", "static", 'z'),
        ],
    })
}

fn fonts(test: &str) -> Fonts {
    let families = serde_json::json!([
        family("harbor", "Harbor", "sans-serif", "OFL-1.1", "active", &["/Feeling/Calm"]),
        family("harbor-mono", "Harbor Mono", "monospace", "OFL-1.1", "active", &["/Feeling/Calm"]),
        family("quay", "Quay", "sans-serif", "Apache-2.0", "active", &["/Feeling/Calm"]),
        family("signal", "Signal", "display", "UFL-1.0", "active", &[]),
        family("harbor-old", "Harbor Old", "sans-serif", "OFL-1.1", "deprecated", &["/Feeling/Calm"]),
        family("harbor-shop", "Harbor Shop", "sans-serif", "CC-BY-NC-4.0", "active", &["/Feeling/Calm"]),
        {"id": "broken"},
    ]);
    let dir = std::env::temp_dir().join(format!("crumpet-fonts-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let answers = vec![
        (format!("{API}/v1/registry/families"), families.to_string()),
        (files_at("harbor"), sources().to_string()),
    ];
    let fonts = Fonts::new(Arc::new(Registry(answers)), dir, Os::Linux);
    fonts.warm_up();
    fonts
}

fn found(fonts: &Fonts, query: &str) -> Vec<String> {
    fonts.search(query, 9).unwrap().into_iter().map(|app| app.id.key).collect()
}

#[test]
fn only_a_font_that_may_be_used_for_anything_is_listed() {
    // Not the one that was replaced, nor the one that is not for paid work.
    assert_eq!(found(&fonts("licence"), "harbor font"), ["harbor", "harbor-mono"]);
}

/// Somebody who looks for Signal wants the app: the font of that name may be among what
/// is found, but not every font with "signal" somewhere in it.
#[test]
fn a_font_is_found_by_part_of_its_name_only_where_a_font_is_asked_for() {
    let fonts = fonts("names");
    assert_eq!(found(&fonts, "harbor"), ["harbor"]);
    assert_eq!(found(&fonts, "Signal"), ["signal"]);
    assert_eq!(found(&fonts, "mono typeface"), ["harbor-mono"]);
    assert!(found(&fonts, "harb").is_empty());
}

#[test]
fn a_font_like_it_is_of_the_same_kind_and_feeling() {
    let near: Vec<String> = fonts("similar").similar("harbor", 9).into_iter().map(|app| app.id.key).collect();
    assert_eq!(near, ["quay"]);
}

#[test]
fn a_fonts_files_are_the_makers_each_with_its_checksum() {
    let files = files_in(&sources().to_string()).unwrap();
    assert_eq!((files.version.as_str(), files.licence.as_str()), ("1.20", "Use it for anything."));
    let names: Vec<&str> = files.files.iter().map(|file| file.name.as_str()).collect();
    // One for each weight and not the one for all; no path; nothing but fonts; none
    // whose checksum cannot be one.
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(names[..2] == ["Harbor-Regular.ttf", "Harbor-Bold.otf"] && names[2].ends_with("Harbor-Thin.ttf"));
    assert!(names.iter().all(|name| !name.contains(['/', '\\'])), "{names:?}");
    let sum = "b".repeat(64);
    assert_eq!(files.files[0].url, format!("{API}/v1/registry/sources/{sum}/download"));
    assert_eq!(files.files[0].sha256, sum);

    // Where there is only the one for every weight, it is that.
    let mut only = sources();
    only["sources"].as_array_mut().unwrap().truncate(1);
    assert_eq!(files_in(&only.to_string()).unwrap().files.len(), 1);
    only["sources"].as_array_mut().unwrap().clear();
    assert!(files_in(&only.to_string()).is_err());
}

#[test]
fn a_font_is_offered_as_one_download_put_among_the_persons_own() {
    let release = fonts("offered").releases("harbor").unwrap().remove(0);
    assert_eq!((release.version.as_str(), release.assets[0].size), ("1.20", 30));
    let asset = &release.assets[0];
    let linux = Platform::preset("linux-x64-debian").unwrap();
    let plan = crate::plan::plan(asset, asset.info.as_ref().unwrap(), &linux);
    assert_eq!(plan.action, crate::plan::Action::PlaceFont);
}

#[test]
fn a_fonts_version_is_the_number_in_what_its_file_says() {
    for (said, number) in [
        ("Version 4.001;git-66647c0bb", "4.001"),
        ("Version 2.137; ttfautohint (v1.8.3)", "2.137"),
        ("1.20", "1.20"),
        ("Version 3.", "3"),
        ("beta", "beta"),
    ] {
        let sha256 = "ab".repeat(32);
        let answer = serde_json::json!({ "family": "Harbor", "sources": [
            { "sha256": sha256, "filename": "Harbor.ttf", "fontVersion": said }] });
        assert_eq!(files_in(&answer.to_string()).unwrap().version, number);
    }
}
