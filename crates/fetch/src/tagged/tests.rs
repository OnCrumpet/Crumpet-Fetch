use super::*;
use crate::error::{Error, Result};
use crate::index::Index;
use crate::model::Release;
use crate::platform::Platform;
use crate::source::Source;
use std::sync::Arc;

#[test]
fn a_tag_is_known_by_each_of_its_words() {
    assert_eq!(words_for("Hack & Slash"), ["hack and slash"]);
    assert_eq!(words_for("Role-playing"), ["role playing", "rpg", "role playing game"]);
    assert_eq!(words_for("RPG")[0], "rpg");
    assert_eq!(words_for("Strategy Game"), ["strategy game", "strategy"], "as Flathub's categories are shown");
    assert_eq!(words_for("Role Playing Game"), ["role playing game", "rpg", "role playing"]);
}

#[test]
fn what_is_truly_of_the_kind_and_well_liked_comes_first() {
    let of = |place, liked, count| worth(Some(place), liked, count, 200_000);
    // As Steam had them on 2026-12-26: Hades before a small game named for the tag,
    // and before a hit that is hardly a roguelite.
    assert!(of(1, 0.98, 144_034) > of(0, 0.82, 743));
    assert!(of(1, 0.98, 144_034) > of(6, 0.96, 62_314));
    // Liked by few of many: after what fits a little less and is liked.
    assert!(of(2, 0.95, 5_568) > of(0, 0.51, 30_498));
    // Three out of three is not better than most of a thousand, and nobody asked is last.
    assert!(of(0, 0.90, 1_000) > of(0, 1.0, 3));
    assert!(of(0, 1.0, 3) > of(0, 0.0, 0));
    for (place, liked, count) in [(None, 0.0, 0), (Some(0), 1.0, u32::MAX), (Some(99), 2.0, 1)] {
        let worth = worth(place, liked, count, 5_000);
        assert!((0.0..=1.0).contains(&worth), "{worth}");
    }
    assert_eq!(best_first(vec![(0.5, 'b'), (0.5, 'c'), (0.9, 'a')]), ['a', 'b', 'c'], "ties keep their order");
}

/// A store that files `games` games under "Story Rich", and says it in German too.
struct Filing(SourceKind, usize);
impl Source for Filing {
    fn kind(&self) -> SourceKind {
        self.0
    }
    fn available_on(&self, _: &Platform) -> bool {
        true
    }
    fn filed_under(&self, tag: &str, _: usize) -> Vec<AppSummary> {
        let games = if tag == "Story Rich" { self.1 } else { 0 };
        (1..=games)
            .map(|n| {
                let mut app = AppSummary::new(AppId::new(self.0, n.to_string()), format!("{} {n}", self.0.label()));
                (app.adult, app.restricted) = (n == 2, n == 3);
                app.min_age = Some(if n == 4 { 16 } else { 7 });
                app
            })
            .collect()
    }
    fn tag_in_english(&self, tag: &str) -> Option<String> {
        (self.0 == SourceKind::Steam && tag == "Komplexe Handlung").then(|| "Story Rich".to_string())
    }
    fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
        Ok(Vec::new())
    }
    fn summary(&self, key: &str) -> Result<AppSummary> {
        let mut app = AppSummary::new(AppId::new(self.0, key), "An app");
        app.categories = vec![if key == "org.example.Player" { "video" } else { "games" }];
        app.game_kind = (key == "org.example.Launcher").then_some("launchers");
        Ok(app)
    }
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        Err(Error::NotFound(key.to_string()))
    }
}

fn catalog(steam: usize, gog: usize) -> Catalog {
    let platform = Platform::preset("linux-x64-arch").unwrap();
    let sources: Vec<Arc<dyn Source>> = vec![
        Arc::new(Filing(SourceKind::Flathub, 0)),
        Arc::new(Filing(SourceKind::Steam, steam)),
        Arc::new(Filing(SourceKind::Gog, gog)),
        Arc::new(Filing(SourceKind::AddOns, 0)),
        Arc::new(Filing(SourceKind::Extensions, 0)),
    ];
    Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default())
}

fn names(found: Option<Vec<AppSummary>>) -> Vec<String> {
    found.unwrap_or_default().into_iter().map(|app| app.name).collect()
}

#[test]
fn a_tag_lists_what_each_store_files_under_it_in_turn_in_any_language() {
    let catalog = catalog(5, 5);
    let game = [AppId::parse("steam:620").unwrap()];
    let wanted = ["Steam 1", "GOG 1", "Steam 4", "GOG 4", "Steam 5", "GOG 5"];
    assert_eq!(names(catalog.tagged("Story Rich", &game, 10)), wanted, "nothing adult or not recommended");
    assert_eq!(names(catalog.tagged("Komplexe Handlung", &game, 10)), wanted);
    assert_eq!(names(catalog.tagged("Story Rich", &game, 3)).len(), 3);
}

#[test]
fn a_tag_is_searched_for_where_it_is_no_kind_of_game() {
    let catalog = catalog(5, 5);
    let ask = |of: &str, tag: &str| {
        catalog.tagged(tag, &of.split(' ').map(|of| AppId::parse(of).unwrap()).collect::<Vec<_>>(), 10)
    };
    assert!(ask("steam:620", "Gardening").is_none() && ask("steam:620", " ").is_none(), "no store knows it");
    assert!(ask("flathub:org.example.Player", "Story Rich").is_none(), "not a game's tag");
    assert!(ask("flathub:org.example.Launcher", "Story Rich").is_none(), "nor is a launcher's");
    assert!(ask("flathub:org.example.Game", "Story Rich").is_some());
    for add_on in ["addon:github/world-of-warcraft/ann/Bars", "ext:open-vsx/ann/bars"] {
        assert!(ask(add_on, "Story Rich").is_none(), "{add_on} is filed under games, and is none");
    }
    assert!(ask("flathub:org.example.Player steam:620", "Story Rich").is_some(), "one of its sources knows");
    // Too few to be worth a page: Steam's 1, 4 and 5 are left of five.
    assert!(super::tests::catalog(5, 0).tagged("Story Rich", &[AppId::parse("steam:620").unwrap()], 10).is_none());
}

#[test]
fn a_tag_keeps_to_family_modes_age_and_to_the_stores_switched_on() {
    let mut catalog = catalog(9, 9);
    let game = [AppId::parse("steam:620").unwrap()];
    catalog.parental.family_mode = true;
    catalog.parental.up_to_age = Some(12);
    let shown = names(catalog.tagged("Story Rich", &game, 30));
    assert!(shown.contains(&"Steam 5".to_string()) && !shown.iter().any(|name| name.ends_with(" 4")), "{shown:?}");
    catalog.disabled = vec![SourceKind::Steam];
    assert!(names(catalog.tagged("Story Rich", &game, 30)).iter().all(|name| name.starts_with("GOG")));
}
