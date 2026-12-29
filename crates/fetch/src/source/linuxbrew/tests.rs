use super::*;

/// Homebrew's lists, cut short, in the shape they had on 2026-12-29.
struct Brew;
impl Http for Brew {
    fn get(&self, url: &str) -> Result<String> {
        let formula = |name: &str, files: serde_json::Value, revision: u32, disabled: bool| {
            Ok(serde_json::json!({
                "name": name, "desc": "Looks for text", "license": "MIT", "homepage": "https://quay.example/",
                "versions": {"stable": "2.1.0", "head": "HEAD", "bottle": true}, "revision": revision,
                "bottle": {"stable": {"files": files}}, "deprecated": false, "disabled": disabled,
            })
            .to_string())
        };
        let linux = serde_json::json!({"x86_64_linux": {}, "arm64_tahoe": {}});
        match url.strip_prefix(super::super::homebrew::BREW_API).unwrap_or(url) {
            "/analytics/install-on-request/homebrew-core/30d.json" => Ok(serde_json::json!({
            "category": "formula_install_on_request", "formulae": {
                "quay": [{"formula": "quay", "count": "1,204"}, {"formula": "quay --HEAD", "count": "3"}],
                "quay-server": [{"formula": "quay-server", "count": "80,981"}],
                "quay-mac": [{"formula": "quay-mac", "count": "9"}],
                "quay-gone": [{"formula": "quay-gone", "count": "8"}],
                "ann/tap/quay": [{"formula": "ann/tap/quay", "count": "99,999"}],
            }})
            .to_string()),
            "/formula/quay.json" => formula("quay", linux, 2, false),
            "/formula/quay-server.json" => formula("quay-server", serde_json::json!({"all": {}}), 0, false),
            "/formula/quay-mac.json" => formula("quay-mac", serde_json::json!({"arm64_tahoe": {}}), 0, false),
            "/formula/quay-off.json" => formula("quay-off", linux, 0, true),
            _ => Err(Error::NotFound(url.to_string())),
        }
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
}

fn brew(test: &str) -> (LinuxBrew, PathBuf) {
    let prefix = std::env::temp_dir().join(format!("crumpet-linuxbrew-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&prefix);
    let platform = Platform::preset("linux-x64-debian").unwrap();
    (LinuxBrew::new(Arc::new(Brew), &platform).installed_under(&prefix), prefix)
}

#[test]
fn a_formula_is_found_only_where_it_is_ready_built_for_this_computer() {
    let (brew, _) = brew("search");
    let (hits, all) = brew.search_in_full("quay", 9).unwrap();
    // The one of that name first, though another is asked for more; not the one for Macs
    // alone, nor one of somebody's own list, nor one whose details did not come.
    let keys: Vec<&str> = hits.iter().map(|app| app.id.key.as_str()).collect();
    assert_eq!(keys, ["formula/quay", "formula/quay-server"]);
    assert_eq!(hits[0].popularity, Some(1207));
    assert!(!all, "one could not be fetched, which is said");
    assert!(brew.search("q", 9).unwrap().is_empty());
}

#[test]
fn a_formula_is_installed_by_homebrew_at_the_version_its_folder_will_have() {
    let (brew, _) = brew("releases");
    let release = brew.releases("formula/quay").unwrap().remove(0);
    assert_eq!(release.version, "2.1.0_2", "built again twice");
    let asset = &release.assets[0];
    let linux = Platform::preset("linux-x64-debian").unwrap();
    let plan = crate::plan::plan(asset, asset.info.as_ref().unwrap(), &linux);
    assert_eq!(plan.command.as_deref(), Some("brew install quay"));
    for none in ["formula/quay-mac", "formula/quay-off"] {
        assert!(brew.releases(none).unwrap().is_empty(), "{none}");
    }
    assert!(brew.releases("quay").is_err(), "that would be a Mac app's name");
}

#[test]
fn what_homebrew_installed_is_known_by_its_folders() {
    let (brew, prefix) = brew("installed");
    assert!(brew.installed_names().is_empty());
    let put = |name: &str, version: &str, receipt: &str| {
        let folder = prefix.join("Cellar").join(name).join(version);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("INSTALL_RECEIPT.json"), receipt).unwrap();
    };
    put("quay", "2.9.0", r#"{"installed_on_request": true}"#);
    put("quay", "2.10.0", r#"{"installed_on_request": true}"#);
    put("openssl@3", "3.6", r#"{"installed_on_request": false}"#);
    // One that was cut short has no receipt.
    std::fs::create_dir_all(prefix.join("Cellar/quay-server/1.0")).unwrap();

    // What came along with another is there, but is not something the person installed.
    assert_eq!(brew.installed_names(), ["formula/quay"]);
    assert_eq!(brew.on_device("formula/quay"), Some(("2.10.0".into(), None)));
    assert!(brew.on_device("formula/openssl@3").is_some());
    assert!(brew.on_device("formula/quay-server").is_none() && brew.on_device("quay").is_none());
}

#[test]
fn it_is_for_the_linux_systems_its_programs_run_on() {
    let (brew, _) = brew("systems");
    let on = |preset: &str| brew.available_on(&Platform::preset(preset).unwrap());
    assert!(on("linux-x64-debian") && on("linux-x64-fedora") && on("linux-x64-arch"));
    assert!(!on("linux-x64-alpine"), "musl");
    assert!(!on("windows-x64"));
}
