use super::*;
use crate::catalog::Catalog;

const ENTRY: &str = "[Desktop Entry]\nType=Application\nName=Crumpet Browser\nExec=crumpet-browser %U\n";

fn catalog_on(preset: &str, menu: &Path) -> Catalog {
    let mut catalog = Catalog::demo(Platform::preset(preset).unwrap());
    catalog.look_for_built_in(menu);
    catalog
}

#[test]
fn what_came_with_crumpet_os_is_installed_there_and_nowhere_else() {
    let menu = std::env::temp_dir().join(format!("crumpet-built-in-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&menu);
    std::fs::create_dir_all(&menu).unwrap();
    let browser = AppId::new(SourceKind::GitHub, crate::source::web::BROWSER);
    let has_it = |catalog: &Catalog| catalog.installed_programs().into_iter().find(|(id, _, _)| *id == browser);

    // An image without it: offered like any other app.
    let without = catalog_on("crumpet-os-tv", &menu);
    assert!(!without.is_built_in(&browser) && has_it(&without).is_none());
    assert_eq!(without.details(&browser).unwrap().summary.installed_version, None);

    let entry = menu.join("io.github.oncrumpet.browser.desktop");
    std::fs::write(&entry, ENTRY).unwrap();
    let with = catalog_on("crumpet-os-tv", &menu);
    assert!(with.is_built_in(&AppId::new(SourceKind::GitHub, "oncrumpet/crumpet-browser")), "however it is written");
    assert_eq!(has_it(&with).unwrap(), (browser.clone(), "Crumpet Browser".to_string(), Some(entry)));
    assert_eq!(with.details(&browser).unwrap().summary.installed_version.as_deref(), Some("installed"));

    // The same file on another system is some package's.
    let arch = catalog_on("linux-tv", &menu);
    assert!(!arch.is_built_in(&browser) && has_it(&arch).is_none());
    let _ = std::fs::remove_dir_all(&menu);
}
