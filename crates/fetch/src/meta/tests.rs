//! The fixtures in `tests/fixtures/meta` are the real services' answers of
//! 2026-12-13, cut down to what is read (Wikidata's, Wikipedia's, OSV.dev's, GitHub's,
//! Scorecard's, F-Droid's, endoflife.date's, Repology's, ProtonDB's; Does It ARM's of
//! 2026-12-29). SteamGridDB's and
//! IsThereAnyDeal's are written from their published API descriptions: no key was at
//! hand to ask them.

use super::*;
use crate::error::{Error, Result};
use crate::model::{AppId, AppSummary};
use std::sync::Mutex;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/meta/", $name))
    };
}

mod safety;

/// Answers by a piece of the address they are for; anything else is not found.
#[derive(Default)]
struct Web {
    pages: Vec<(String, String)>,
    asked: Mutex<Vec<String>>,
    /// Addresses that fail as if offline.
    down: Vec<String>,
    /// A file given in parts, at any address.
    file: Vec<u8>,
}

impl Web {
    fn with(pages: &[(&str, &str)]) -> Web {
        Web { pages: pages.iter().map(|(at, body)| (at.to_string(), body.to_string())).collect(), ..Web::default() }
    }

    fn answer(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        if self.down.iter().any(|at| url.contains(at.as_str())) {
            return Err(Error::Network("offline".into()));
        }
        self.pages
            .iter()
            .find(|(at, _)| url.contains(at.as_str()))
            .map(|(_, body)| body.clone())
            .ok_or_else(|| Error::NotFound(url.to_string()))
    }

    fn asked(&self, piece: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|url| url.contains(piece)).count()
    }
}

impl Http for Web {
    fn get_range(&self, url: &str, from: u64, length: u64) -> Result<Vec<u8>> {
        self.asked.lock().unwrap().push(url.to_string());
        if self.down.iter().any(|at| url.contains(at.as_str())) {
            return Err(Error::Status { code: 503, url: url.to_string() });
        }
        let part = self.file.get(from as usize..(from + length) as usize);
        part.map(<[u8]>::to_vec).ok_or_else(|| Error::Unsupported("only whole".into()))
    }
    fn get(&self, url: &str) -> Result<String> {
        self.answer(url)
    }
    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        // A Repology lookup lands on its project: the answer here is where.
        let body = self.answer(url)?;
        Ok((body.clone(), body))
    }
    fn post_json(&self, url: &str, body: &str) -> Result<String> {
        self.answer(&format!("{url} {body}"))
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.answer(url)
    }
    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.answer(&format!("{url} {authorization}"))
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.into()))
    }
}

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crumpet-meta-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn hades() -> Known {
    Known {
        app: "steam:1145360".into(),
        name: "Hades".into(),
        steam: Some("1145360".into()),
        has_art: true,
        ..Known::default()
    }
}

/// Wikidata's answers for Hades, found by its Steam id, and Wikipedia's.
const HADES_PAGES: [(&str, &str); 4] = [
    ("srsearch=haswbstatement%3AP1733%3D1145360", fixture!("wikidata_search_hades.json")),
    ("action=wbgetentities&ids=Q59756366", fixture!("wikidata_hades.json")),
    ("props=labels", fixture!("wikidata_labels_hades.json")),
    ("en.wikipedia.org/api/rest_v1/page/summary/Hades_%28video_game%29", fixture!("wikipedia_hades.json")),
];

#[test]
fn a_game_is_found_by_its_steam_id_and_read_through() {
    let web = Web::with(&HADES_PAGES);
    let found = wikidata::identify(&web, &hades(), "en", None, true).unwrap();
    let identity = found.identity.unwrap();
    assert!(found.candidates.is_empty());
    assert_eq!(identity.item, "Q59756366");
    // Its name is the one it has in every language ("mul"), there being no English one.
    assert_eq!(identity.name, "Hades");
    assert_eq!(identity.developers, ["Supergiant Games"]);
    assert_eq!(identity.released, "2020-09-17");
    assert_eq!(identity.series, ["Hades"]);
    assert_eq!(identity.how_long_to_beat, "https://howlongtobeat.com/game/62941");
    assert_eq!(identity.ids.itad.as_deref(), Some("hades"));
    assert_eq!(identity.ids.igdb, ["113112"], "the number, not IGDB's name for it");
    assert!(identity.game);
    let pegi = identity.ratings.iter().find(|rating| rating.board == "PEGI").unwrap();
    assert_eq!((pegi.rating.as_str(), pegi.age), ("PEGI 12", Some(12)));
    let esrb = identity.ratings.iter().find(|rating| rating.board == "ESRB").unwrap();
    assert_eq!((esrb.rating.as_str(), esrb.age), ("Teen", None), "a rating with no number says no age");
    assert_eq!(identity.credit.matched, Matched::SteamId);
    assert_eq!(identity.credit.licence, "CC0 1.0");
    assert_eq!(identity.credit.link, "https://www.wikidata.org/wiki/Q59756366");
    assert_eq!(identity.wikipedia.get("en").map(String::as_str), Some("Hades (video game)"));

    let about = wikipedia::about(&web, &identity, "de").unwrap().unwrap();
    assert_eq!(about.language, "en", "no German article was asked for: English");
    assert!(about.text.starts_with("Hades is a 2020 roguelike"));
    assert_eq!(about.credit.link, "https://en.wikipedia.org/wiki/Hades_(video_game)");
    assert_eq!((about.credit.licence.as_str(), about.credit.matched), ("CC BY-SA 4.0", Matched::Wikidata));
}

#[test]
fn every_number_igdb_has_for_a_game_is_kept_once() {
    let one = |number: &str| {
        format!(
            r#"{{"rank":"normal","mainsnak":{{"datavalue":{{"value":"x"}}}},"qualifiers":{{"P9043":[{{"datavalue":{{"value":"{number}"}}}}]}}}}"#
        )
    };
    let numbers = ["103329", "136604", "103329", "not a number"].map(one).join(",");
    let all = format!(
        r#"{{"entities":{{"Q2":{{"id":"Q2","labels":{{"en":{{"value":"Lantern"}}}},"claims":{{"P5794":[{numbers}]}}}}}}}}"#
    );
    let web = Web::with(&[("wbgetentities", &all)]);
    let lantern = Known { app: "own:lantern".into(), name: "Lantern".into(), ..Known::default() };
    let found = wikidata::identify(&web, &lantern, "en", Some(&Choice::Item("Q2".into())), true).unwrap();
    assert_eq!(found.identity.unwrap().ids.igdb, ["103329", "136604"]);
}

#[test]
fn a_channel_at_youtube_is_the_items_own_and_else_a_games_makers() {
    let id = |n: usize| format!("UC{n:022}");
    let channel = |n: usize, more: &str| {
        format!(r#"{{"rank":"normal","mainsnak":{{"datavalue":{{"value":"{}"}}}}{more}}}"#, id(n))
    };
    let named = |name: &str| format!(r#","qualifiers":{{"P1810":[{{"datavalue":{{"value":"{name}"}}}}]}}"#);
    let ended = r#","qualifiers":{"P582":[{"datavalue":{"value":{"time":"+2020-01-01T00:00:00Z"}}}]}"#;
    let points = |to: &str| format!(r#"{{"rank":"normal","mainsnak":{{"datavalue":{{"value":{{"id":"{to}"}}}}}}}}"#);
    let page = |channels: &[String], class: &str| {
        format!(
            r#"{{"entities":{{"Q2":{{"id":"Q2","labels":{{"en":{{"value":"Lantern"}}}},"claims":{{"P31":[{}],"P178":[{}],"P123":[{},{}],"P2397":[{}]}}}}}}}}"#,
            points(class),
            points("Q31"),
            points("Q31"),
            points("Q32"),
            channels.join(",")
        )
    };
    let lantern = Known { app: "own:lantern".into(), name: "Lantern".into(), ..Known::default() };
    let read = |web: &Web| {
        let found = wikidata::identify(web, &lantern, "en", Some(&Choice::Item("Q2".into())), true).unwrap();
        let channels = found.identity.unwrap().ids.youtube;
        channels.into_iter().map(|channel| (channel.id, channel.makers)).collect::<Vec<_>>()
    };
    // One YouTube made up, one that is no more, one that is no id, and its own two.
    let own = [
        channel(1, &named("Lantern - Topic")),
        channel(2, ended),
        r#"{"rank":"normal","mainsnak":{"datavalue":{"value":"@lantern"}}}"#.to_string(),
        channel(3, &named("Lantern")),
        channel(4, ""),
        channel(3, ""),
    ];
    let with_own = page(&own, "Q7889");
    let web = Web::with(&[("wbgetentities", &with_own)]);
    assert_eq!(read(&web), [(id(3), false), (id(4), false)]);
    assert_eq!(web.asked("wbgetclaims"), 0, "nobody else's is wanted");

    // Without its own: whoever made it, then whoever published it, one of each and asked once.
    let made = format!(r#"{{"claims":{{"P2397":[{},{}]}}}}"#, channel(5, ""), channel(6, ""));
    let none = page(&own[..2], "Q7889");
    let web = Web::with(&[("wbgetentities", &none), ("entity=Q31&", &made)]);
    assert_eq!(read(&web), [(id(5), true)], "and one that does not answer loses nothing");
    assert_eq!((web.asked("entity=Q31&property=P2397"), web.asked("entity=Q32&")), (1, 1));
    // An app's makers make much else, and are not asked.
    let app = page(&[], "Q7397");
    let web = Web::with(&[("wbgetentities", &app), ("entity=Q31&", &made)]);
    assert!(read(&web).is_empty() && web.asked("wbgetclaims") == 0);
}

#[test]
fn a_makers_channel_that_did_not_come_is_asked_for_again_soon() {
    let dir = temp("channels");
    let known = Known { app: "own:lantern".into(), name: "Lantern".into(), ..Known::default() };
    let choices = dir.join("choices.json");
    choose(&choices, &known.app, Some(Choice::Item("Q2".into()))).unwrap();
    let ask = Ask { language: "en".into(), country: "US".into(), choices, ..Ask::default() };
    let id = format!("UC{:022}", 5);
    let game = r#"{"entities":{"Q2":{"id":"Q2","labels":{"en":{"value":"Lantern"}},"claims":{
        "P31":[{"rank":"normal","mainsnak":{"datavalue":{"value":{"id":"Q7889"}}}}],
        "P178":[{"rank":"normal","mainsnak":{"datavalue":{"value":{"id":"Q31"}}}}]}}}}"#;
    let made =
        format!(r#"{{"claims":{{"P2397":[{{"rank":"normal","mainsnak":{{"datavalue":{{"value":"{id}"}}}}}}]}}}}"#);
    let well = || Web::with(&[("wbgetentities", game), ("entity=Q31&", &made)]);
    let ill = || Web { down: vec!["wbgetclaims".into()], ..well() };
    let channels =
        |web: &Web, now: u64| gather_at(web, &dir, &known, &ask, now, &|_| {}).identity.unwrap().ids.youtube.len();

    let now = 1_800_000_000;
    assert_eq!(channels(&ill(), now), 0);
    let soon = well();
    assert_eq!((channels(&soon, now + 60), soon.asked("wbget")), (0, 0), "not at every page opened");
    assert_eq!(channels(&well(), now + 3600), 1);
    // Another question does not wait: the person says that it is another game.
    let other = dir.join("other.json");
    choose(&other, &known.app, Some(Choice::None)).unwrap();
    let asked = Ask { choices: other, ..ask.clone() };
    let again = temp("channels-chosen");
    assert!(gather_at(&ill(), &again, &known, &ask, now, &|_| {}).identity.is_some());
    assert!(gather_at(&ill(), &again, &known, &asked, now + 60, &|_| {}).identity.is_none());
    let _ = std::fs::remove_dir_all(&again);
    // It is known now, for as long as the rest is, and stays where asking again fails.
    let later = well();
    assert_eq!((channels(&later, now + 3 * 3600), later.asked("wbget")), (1, 0));
    assert_eq!(channels(&ill(), now + 30 * DAY), 1);

    // A maker that Wikidata no longer has: that is an answer, and it has no channel.
    let none = r#"{"error":{"code":"no-such-entity","info":"Could not find an entity with the ID"}}"#;
    let without = || Web::with(&[("wbgetentities", game), ("entity=Q31&", none)]);
    assert_eq!(channels(&without(), now + 60 * DAY), 0);
    let later = without();
    assert_eq!((channels(&later, now + 60 * DAY + 2 * 3600), later.asked("wbget")), (0, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A made-up item, as Wikidata writes one.
fn item(
    id: &str,
    name: &str,
    classes: &[&str],
    developer: Option<&str>,
    year: Option<&str>,
    site: Option<&str>,
) -> String {
    let statement = |property: &str, value: String| {
        format!(r#""{property}":[{{"rank":"normal","mainsnak":{{"datavalue":{{"value":{value}}}}}}}]"#)
    };
    let mut claims: Vec<String> = Vec::new();
    if !classes.is_empty() {
        let all: Vec<String> = classes
            .iter()
            .map(|class| format!(r#"{{"rank":"normal","mainsnak":{{"datavalue":{{"value":{{"id":"{class}"}}}}}}}}"#))
            .collect();
        claims.push(format!(r#""P31":[{}]"#, all.join(",")));
    }
    match developer {
        Some(developer) => claims.push(statement("P178", format!(r#"{{"id":"{developer}"}}"#))),
        // Software all the same: it runs somewhere.
        None => claims.push(statement("P400", r#"{"id":"Q1406"}"#.to_string())),
    }
    if let Some(year) = year {
        claims.push(statement("P577", format!(r#"{{"time":"+{year}-01-01T00:00:00Z","precision":9}}"#)));
    }
    if let Some(site) = site {
        claims.push(statement("P856", format!("\"{site}\"")));
    }
    format!(
        r#""{id}":{{"id":"{id}","labels":{{"en":{{"value":"{name}"}}}},"descriptions":{{"en":{{"value":"about {name}"}}}},"claims":{{{}}}}}"#,
        claims.join(",")
    )
}

fn entities(items: &[String]) -> String {
    format!(r#"{{"entities":{{{}}}}}"#, items.join(","))
}

#[test]
fn by_name_two_facts_must_agree_and_never_with_downloadable_content() {
    let search = r#"{"search":[{"id":"Q1"},{"id":"Q2"},{"id":"Q3"},{"id":"Q4"},{"id":"Q5"},{"id":"Q6"}]}"#;
    let all = entities(&[
        item("Q1", "Lantern", &["Q7889"], Some("Q100"), Some("2019"), None),
        // (Its item says it is a series too, as some do.)
        item("Q2", "Lantern", &["Q7889", "Q7058673"], Some("Q200"), Some("2021"), None),
        // Downloadable content by the same maker, named the same.
        item("Q3", "Lantern", &["Q1066707"], Some("Q300"), Some("2021"), None),
        // Not software at all: a word.
        r#""Q4":{"id":"Q4","labels":{"en":{"value":"Lantern"}},"claims":{}}"#.to_string(),
        // One still to come, by the same maker and with the same name.
        item("Q6", "Lantern", &["Q7889"], Some("Q200"), Some("9030"), None),
        // The series the second one began, by the same maker and with its name.
        item("Q5", "Lantern", &["Q7058673"], Some("Q200"), Some("2021"), None),
    ]);
    let labels = r#"{"entities":{"Q100":{"labels":{"en":{"value":"Old Studio"}}},"Q200":{"labels":{"en":{"value":"Bright Games"}}},"Q300":{"labels":{"en":{"value":"Bright Games"}}}}}"#;
    let web = Web::with(&[("wbsearchentities", search), ("props=labels&", labels), ("wbgetentities", &all)]);
    let lantern = |developer: &str, year: Option<u16>| Known {
        app: "own:lantern".into(),
        name: "Lantern".into(),
        developer: developer.into(),
        year,
        ..Known::default()
    };

    let found = wikidata::identify(&web, &lantern("Bright Games", None), "en", None, true).unwrap();
    let identity = found.identity.unwrap();
    assert_eq!((identity.item.as_str(), identity.credit.matched), ("Q2", Matched::NameAndDeveloper));

    // The same for somebody who reads Arabic, where Wikidata writes the maker in Arabic too.
    let arabic = labels.replace(r#""Q200":{"labels":{"#, r#""Q200":{"labels":{"ar":{"value":"ألعاب مشرقة"},"#);
    let web_in_arabic = Web::with(&[("wbsearchentities", search), ("props=labels&", &arabic), ("wbgetentities", &all)]);
    let found = wikidata::identify(&web_in_arabic, &lantern("Bright Games", None), "ar", None, true).unwrap();
    let identity = found.identity.unwrap();
    assert_eq!((identity.item.as_str(), identity.developers), ("Q2", vec!["ألعاب مشرقة".to_string()]));

    let found = wikidata::identify(&web, &lantern("", Some(2019)), "en", None, true).unwrap();
    assert_eq!(found.identity.unwrap().credit.matched, Matched::NameAndYear);

    // The name alone: nothing attached, and the person is offered what it may be,
    // never the downloadable content, the word or the series.
    let found = wikidata::identify(&web, &lantern("Someone Else", None), "en", None, true).unwrap();
    assert!(found.identity.is_none());
    let offered: Vec<&str> = found.candidates.iter().map(|candidate| candidate.item.as_str()).collect();
    assert_eq!(offered, ["Q1", "Q2", "Q6"]);
    assert_eq!(found.candidates[1].year, Some(2021));
    assert_eq!(found.candidates[0].link, "https://www.wikidata.org/wiki/Q1");

    // The downloadable content of the same year does not make it two.
    let found = wikidata::identify(&web, &lantern("", Some(2021)), "en", None, true).unwrap();
    assert_eq!(found.identity.unwrap().item, "Q2");
}

/// Four questions would be over three seconds of waiting, where the real one is asked.
#[test]
fn nobody_waits_for_their_turn_to_ask_the_made_up_repology() {
    let known = Known { packages: vec![("aur".into(), "no-such-package".into())], ..Known::default() };
    let began = std::time::Instant::now();
    for _ in 0..4 {
        let _ = repology::newest(&crate::demo::DemoHttp, &known, &Ids::default());
    }
    assert!(began.elapsed() < std::time::Duration::from_secs(2), "waited {:?}", began.elapsed());
}

/// The statements as World of Warcraft's, Hearthstone's and Cyberpunk 2077's items had them on
/// 2026-12-29, cut down.
#[test]
fn a_games_genres_how_it_is_played_and_its_score_are_read() {
    let point = |id: &str| format!(r#"{{"rank":"normal","mainsnak":{{"datavalue":{{"value":{{"id":"{id}"}}}}}}}}"#);
    let score = |score: &str, by: &str, reviews: Option<u32>, version: Option<&str>| {
        let item = |property: &str, id: &str| format!(r#""{property}":[{{"datavalue":{{"value":{{"id":"{id}"}}}}}}]"#);
        let mut said = vec![item("P447", by)];
        said.extend(reviews.map(|n| format!(r#""P7887":[{{"datavalue":{{"value":{{"amount":"+{n}"}}}}}}]"#)));
        said.extend(version.map(|version| item("P400", version)));
        let said = said.join(",");
        format!(r#"{{"rank":"normal","mainsnak":{{"datavalue":{{"value":"{score}"}}}},"qualifiers":{{{said}}}}}"#)
    };
    let read = |class: &str, scores: &[String]| {
        let genres = ["Q1", "Q2", "Q3", "Q4"].map(point).join(",");
        let modes = ["Q6895044", "Q719798", "Q1758804"].map(point).join(",");
        let claims =
            format!(r#""P31":[{}],"P136":[{genres}],"P404":[{modes}],"P444":[{}]"#, point(class), scores.join(","));
        let tern = format!(
            r#"{{"entities":{{"Q9":{{"id":"Q9","labels":{{"en":{{"value":"Tern"}}}},"claims":{{{claims}}}}}}}}}"#
        );
        let names = r#"{"entities":{"Q1":{"labels":{"en":{"value":"MMORPG"}}},"Q2":{"labels":{"mul":{"value":"high fantasy"}}},
            "Q3":{"labels":{}},"Q4":{"labels":{"en":{"value":"one too many"}}}}}"#;
        let web = Web::with(&[("ids=Q9&", &tern), ("props=labels", names)]);
        let choice = Choice::Item("Q9".to_string());
        wikidata::identify(&web, &hades(), "en", Some(&choice), true).unwrap().identity.unwrap()
    };
    let (opencritic, metacritic, kritikanstvo, windows) = ("Q21039459", "Q150248", "Q117190337", "Q1406");
    let warcraft = read("Q7889", &[score("90/100", kritikanstvo, Some(7), None)]);
    assert_eq!(warcraft.genres, ["MMORPG", "high fantasy"]);
    assert_eq!(warcraft.modes, ["Multiplayer", "Co-op"]);
    let said = |identity: wikidata::Identity| identity.score.map(|s| (s.score, s.by, s.reviews));
    assert_eq!(said(warcraft), Some((90, "Kritikanstvo".to_string(), Some(7))));
    // OpenCritic's average, not how many recommend it; and before anybody else's.
    let every = [
        score("66%", opencritic, Some(225), None),
        score("57/100", metacritic, Some(38), Some("Q5014725")),
        score("86/100", metacritic, Some(92), Some(windows)),
        score("76/100", opencritic, Some(220), None),
    ];
    assert_eq!(said(read("Q7889", &every)), Some((76, "OpenCritic".to_string(), Some(220))));
    // One version's score only where it is Windows's.
    assert_eq!(said(read("Q7889", &every[1..3])), Some((86, "Metacritic".to_string(), Some(92))));
    assert_eq!(said(read("Q7889", &every[1..2])), None);
    // One site's preferred score hides neither another site's nor counts before it.
    // Nor, where it is another version's, the same site's for Windows.
    let ranked = |score: &str, rank: &str| score.replacen("normal", rank, 1);
    let preferred = ranked(&every[2], "preferred");
    assert_eq!(said(read("Q7889", &[preferred, every[3].clone()])), Some((76, "OpenCritic".to_string(), Some(220))));
    let elsewhere = ranked(&every[1], "preferred");
    assert_eq!(said(read("Q7889", &[elsewhere, every[2].clone()])), Some((86, "Metacritic".to_string(), Some(92))));
    let fewer = ranked(&score("80/100", metacritic, Some(20), None), "preferred");
    assert_eq!(said(read("Q7889", &[every[2].clone(), fewer])), Some((80, "Metacritic".to_string(), Some(20))));
    assert_eq!(said(read("Q7889", &[ranked(&every[3], "deprecated")])), None);
    // Too few reviews, somebody's own review, and no number.
    let little = [score("90/100", kritikanstvo, Some(4), None), score("10/10", "Q2366665", None, None)];
    assert_eq!(said(read("Q7889", &little)), None);
    assert_eq!(
        said(read("Q7889", &[score("★★★★★", opencritic, None, None), score("101/100", opencritic, None, None)])),
        None
    );
    // An app that is no game has none of them.
    let app = read("Q7397", &every);
    assert!(app.genres.is_empty() && app.modes.is_empty() && app.score.is_none());
}

/// The statements as Portal 2's, Stardew Valley's, World of Warcraft's and Hades's items had
/// them on 2026-12-29, cut down.
#[test]
fn a_games_engine_music_players_and_trailer_are_read() {
    let point = |id: &str, said: &str| {
        format!(r#"{{"rank":"normal","mainsnak":{{"datavalue":{{"value":{{"id":"{id}"}}}}}},"qualifiers":{{{said}}}}}"#)
    };
    let number = |n: &str, version: &str| {
        let said = if version.is_empty() { String::new() } else { is("P400", version) };
        format!(
            r#"{{"rank":"normal","mainsnak":{{"datavalue":{{"value":{{"amount":"{n}","unit":"1"}}}}}},"qualifiers":{{{said}}}}}"#
        )
    };
    fn is(property: &str, id: &str) -> String {
        format!(r#""{property}":[{{"datavalue":{{"value":{{"id":"{id}"}}}}}}]"#)
    }
    let video = |id: &str, said: &[String]| {
        format!(
            r#"{{"rank":"normal","mainsnak":{{"datavalue":{{"value":"{id}"}}}},"qualifiers":{{{}}}}}"#,
            said.join(",")
        )
    };
    let titled = |title: &str| format!(r#""P1476":[{{"datavalue":{{"value":{{"text":"{title}","language":"en"}}}}}}]"#);
    let read = |class: &str, claims: &[(&str, Vec<String>)]| {
        let claims: Vec<String> = claims.iter().map(|(p, all)| format!(r#""{p}":[{}]"#, all.join(","))).collect();
        let claims = format!(r#""P31":[{}],{}"#, point(class, ""), claims.join(","));
        let tern = format!(
            r#"{{"entities":{{"Q9":{{"id":"Q9","labels":{{"en":{{"value":"Tern"}}}},"claims":{{{claims}}}}}}}}}"#
        );
        let names = r#"{"entities":{"Q1":{"labels":{"en":{"value":"Source"}}},"Q2":{"labels":{"en":{"value":"An older one"}}},
            "Q3":{"labels":{"mul":{"value":"Mike Morasky"}}}}}"#;
        let web = Web::with(&[("ids=Q9&", &tern), ("props=labels", names)]);
        let choice = Choice::Item("Q9".to_string());
        let read = wikidata::identify(&web, &hades(), "en", Some(&choice), true).unwrap().identity.unwrap();
        assert!(web.asked("") <= 2, "all the names in one request");
        read
    };
    let game = "Q7889";
    let trailer = |all: &[String]| read(game, &[("P1651", all.to_vec())]).trailer;
    let players = |fewest: &[String], most: &[String], mode: &str| {
        let claims = [("P1872", fewest.to_vec()), ("P1873", most.to_vec()), ("P404", vec![point(mode, "")])];
        read(game, &claims).players.map(|players| (players.fewest, players.most))
    };
    let (alone, together) = ("Q208850", "Q6895044");
    let one = || number("+1", "");

    let moved = r#""P582":[{"datavalue":{"value":{"time":"+2021-12-01T00:00:00Z"}}}]"#;
    let all = [
        ("P408", vec![point("Q2", moved), point("Q1", "")]),
        ("P86", vec![point("Q3", "")]),
        ("P1872", vec![one()]),
        ("P1873", vec![number("+2", "")]),
        ("P1651", vec![video("vlVSJ0AvZe0", &[is("P3831", "Q65972034")])]),
    ];
    let portal = read(game, &all);
    assert_eq!((portal.engines, portal.composers), (vec!["Source".to_string()], vec!["Mike Morasky".to_string()]));
    assert_eq!(portal.players, Some(wikidata::Players { fewest: Some(1), most: 2 }));
    assert_eq!(portal.trailer, "https://www.youtube.com/watch?v=vlVSJ0AvZe0");

    // Two numbers for one thing say neither; another version's is not this one's.
    assert_eq!(players(&[one()], &[number("+8", ""), number("+4", "")], together), None);
    assert_eq!(players(&[one()], &[number("+8", "Q5014725"), number("+4", "Q1406")], together), Some((Some(1), 4)));
    assert_eq!(players(&[one()], &[number("+8", "Q5014725")], together), None);
    assert_eq!(players(&[], &[number("+16", "")], together), Some((None, 16)));
    assert_eq!(players(&[one()], &[one()], alone), Some((Some(1), 1)));
    // Not one at most where others can join, not fewer than the fewest, no odd numbers.
    assert_eq!(players(&[one()], &[one()], together), None);
    assert_eq!(players(&[number("+4", "")], &[number("+2", "")], together), None);
    for odd in ["+0", "-1", "+2.5", "+99999999999999", "many"] {
        assert_eq!(players(&[], &[number(odd, "")], together), None, "{odd}");
    }

    // What is not said to be a trailer may be anything.
    assert_eq!(trailer(&[video("AVj79BoRNK8", &[])]), "");
    assert_eq!(trailer(&[video("AVj79BoRNK8", &[titled("Let's play, part 1")])]), "");
    assert_eq!(trailer(&[video("AVj79BoRNK8", &[is("P3831", "Q1"), titled("The trailer park")])]), "");
    assert_eq!(
        trailer(&[video("ot7uXNQskhs", &[titled("Stardew Valley Trailer")])]),
        "https://www.youtube.com/watch?v=ot7uXNQskhs"
    );
    // The launch's before the teaser, and another language's last.
    let several = [
        video("aaaaaaaaaaa", &[is("P3831", "Q101002274"), is("P407", "Q7737")]),
        video("bbbbbbbbbbb", &[is("P3831", "Q101002364")]),
        video("ccccccccccc", &[is("P3831", "Q101002274"), is("P407", "Q1860")]),
    ];
    assert_eq!(trailer(&several), "https://www.youtube.com/watch?v=ccccccccccc");
    assert_eq!(trailer(&several[..1]), "https://www.youtube.com/watch?v=aaaaaaaaaaa");
    // No address is made of what is not a video's id.
    assert_eq!(trailer(&[video("x&list=evil", &[is("P3831", "Q65972034")])]), "");
    assert_eq!(trailer(&[video("short", &[is("P3831", "Q65972034")])]), "");

    // Firefox has "software engines" too (Gecko): only a game's are told.
    let app = read("Q7397", &all);
    assert!(app.engines.is_empty() && app.composers.is_empty() && app.players.is_none() && app.trailer.is_empty());
}

#[test]
fn the_persons_choice_is_kept_and_goes_first() {
    let dir = temp("choice");
    let file = choices_file(&dir);
    assert_eq!(chosen(&file, "own:lantern"), None);
    choose(&file, "own:lantern", Some(Choice::Item("Q2".into()))).unwrap();
    choose(&file, "own:other", Some(Choice::None)).unwrap();
    assert_eq!(chosen(&file, "own:lantern"), Some(Choice::Item("Q2".into())));
    assert_eq!(chosen(&file, "own:other"), Some(Choice::None));
    assert!(choose(&file, "own:lantern", Some(Choice::Item("not an item".into()))).is_err());
    choose(&file, "own:other", None).unwrap();
    assert_eq!(chosen(&file, "own:other"), None, "forgotten");

    let all = entities(&[item("Q2", "Lantern", &["Q7889"], None, Some("2021"), None)]);
    let web = Web::with(&[("wbgetentities", &all)]);
    let lantern = Known { app: "own:lantern".into(), name: "Lantern".into(), ..Known::default() };
    let found = wikidata::identify(&web, &lantern, "en", Some(&Choice::Item("Q2".into())), true).unwrap();
    assert_eq!(found.identity.unwrap().credit.matched, Matched::Chosen);
    // "None of these": nothing is asked at all.
    let found = wikidata::identify(&web, &lantern, "en", Some(&Choice::None), true).unwrap();
    assert_eq!(found, wikidata::Found::default());
    assert_eq!(web.asked("wbgetentities"), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_website_shared_by_its_makers_matches_only_with_the_name() {
    let shared = r#"{"query":{"search":[{"title":"Q10"},{"title":"Q11"}]}}"#;
    let all = entities(&[
        item("Q10", "Bright Games", &[], Some("Q1"), None, Some("https://bright.example/")),
        item("Q11", "Lantern", &["Q7889"], None, None, Some("https://bright.example/")),
    ]);
    let web = Web::with(&[("P856", shared), ("wbgetentities", &all), ("props=labels", r#"{"entities":{}}"#)]);
    let known = Known {
        app: "web:x".into(),
        name: "Lantern".into(),
        website: Some("https://www.bright.example".into()),
        ..Known::default()
    };
    let found = wikidata::identify(&web, &known, "en", None, true).unwrap();
    let identity = found.identity.unwrap();
    assert_eq!((identity.item.as_str(), identity.credit.matched), ("Q11", Matched::NameAndWebsite));
}

#[test]
fn what_a_listing_knows_is_gathered_from_each_of_its_sources() {
    let mut gog = AppSummary::new(AppId::new(SourceKind::Gog, "1207658787"), "Heroes of Might and Magic® 3: Complete");
    gog.homepage = "https://www.gog.com/en/game/heroes_of_might_and_magic_3_complete_edition".into();
    let mut known = Known::of(&gog);
    assert_eq!(known.gog.as_deref(), Some("1207658787"));
    assert_eq!(known.gog_page.as_deref(), Some("game/heroes_of_might_and_magic_3_complete_edition"));
    assert_eq!(known.website, None, "a store's page is not the game's website");

    let mut flathub = AppSummary::new(AppId::new(SourceKind::Flathub, "tv.kodi.Kodi"), "Kodi");
    flathub.homepage = "https://kodi.tv/".into();
    flathub.links = vec![("source", "https://github.com/xbmc/xbmc.git".into())];
    flathub.version = Some("21.3".into());
    known.also(&flathub);
    assert_eq!(known.flathub.as_deref(), Some("tv.kodi.Kodi"));
    assert_eq!(known.website.as_deref(), Some("https://kodi.tv/"));
    assert_eq!(known.repository.as_deref(), Some("https://github.com/xbmc/xbmc"));
    assert_eq!(known.github().as_deref(), Some("xbmc/xbmc"));
    assert_eq!(known.version, "21.3");

    let aur = AppSummary::new(AppId::new(SourceKind::Aur, "kodi-git"), "kodi-git");
    known.also(&aur);
    assert_eq!(known.packages, [("aur".to_string(), "kodi-git".to_string())]);
    assert_eq!(
        code_address("http://gitlab.com/group/project/-/tree/main").as_deref(),
        Some("https://gitlab.com/group/project")
    );
    assert_eq!(code_address("https://example.org/a/b"), None);
}

#[test]
fn names_are_compared_as_people_write_them() {
    assert_eq!(plain_name("Heroes of Might & Magic III"), plain_name("heroes of might and magic iii"));
    assert_eq!(plain_name("The Witcher® 3"), plain_name("Witcher 3"));
    assert_ne!(plain_name("Hades II"), plain_name("Hades"));
    assert_eq!(plain_name("   "), "");
}

#[test]
fn gathering_asks_each_part_when_due_and_keeps_what_it_had_when_a_place_fails() {
    let dir = temp("gather");
    let mut pages: Vec<(&str, &str)> = [&HADES_PAGES[..], &safety::LISTS].concat();
    pages.push(("protondb.com/api/v1/reports/summaries/1145360.json", fixture!("protondb_hades.json")));
    // (Its maker has no channel at YouTube.)
    pages.push(("wbgetclaims", r#"{"claims":{}}"#));
    let found = r#"{"found":true,"game":{"id":"018d937f-33f0-7200-80fc-87f769196c84","slug":"hades","title":"Hades"}}"#;
    pages.push(("api.isthereanydeal.com/games/lookup/v1?key=the-key&appid=1145360", found));
    pages.push(("api.isthereanydeal.com/games/prices/v3?key=the-key&country=US", ITAD_PRICES));
    let web = Web::with(&pages);
    let ask = Ask {
        language: "en".into(),
        country: "US".into(),
        choices: dir.join("choices.json"),
        price_record: dir.join("seen.json"),
        ..Ask::default()
    };
    let told = Mutex::new(0);
    let now = 1_800_000_000;
    let meta = gather_at(&web, &dir, &hades(), &ask, now, &|_| *told.lock().unwrap() += 1);
    assert_eq!(meta.identity.as_ref().unwrap().item, "Q59756366");
    assert!(meta.about.is_some());
    let proton = meta.proton.as_ref().unwrap();
    assert_eq!((proton.tier.as_str(), proton.reports, proton.credit.licence.as_str()), ("platinum", 765, "ODbL 1.0"));
    // What it has nothing to ask by is not asked: no code, no F-Droid id, no key.
    assert!(meta.security.is_none() && meta.scorecard.is_none() && meta.anti_features.is_none());
    assert!(meta.art.is_none() && meta.prices.is_none());
    assert_eq!(web.asked("isthereanydeal"), 0, "prices only with the person's own key");
    assert!(*told.lock().unwrap() >= 3, "each part is told as it comes");
    assert_eq!(kept(&dir, &hades()), Some(meta.clone()));

    // An hour on, nothing is due: nothing is asked.
    let before = web.asked.lock().unwrap().len();
    let again = gather_at(&web, &dir, &hades(), &ask, now + 3600, &|_| {});
    assert_eq!(web.asked.lock().unwrap().len(), before);
    assert_eq!(again, meta);

    // Two days on, ProtonDB is due again, and offline: what it said stays, and it is
    // not asked again within the hour.
    let offline = Web { down: vec!["protondb.com".into()], ..Web::with(&pages) };
    let later = gather_at(&offline, &dir, &hades(), &ask, now + 2 * DAY, &|_| {});
    assert_eq!(later.proton, meta.proton);
    assert_eq!(offline.asked("protondb.com"), 1);
    gather_at(&offline, &dir, &hades(), &ask, now + 2 * DAY + 60, &|_| {});
    assert_eq!(offline.asked("protondb.com"), 1, "not asked again within the hour");

    // Asked for in another language: Wikidata and Wikipedia again, the prices not.
    let german = Ask { language: "de".into(), ..ask.clone() };
    let web = Web::with(&pages);
    gather_at(&web, &dir, &hades(), &german, now + 2 * DAY + 120, &|_| {});
    assert_eq!(web.asked("wikipedia.org"), 1);
    assert_eq!(web.asked("protondb"), 0);

    // The person gives an IsThereAnyDeal key: prices are asked at once.
    let keyed = Ask { itad_key: Some("the-key".into()), ..german };
    let web = Web::with(&pages);
    let priced = gather_at(&web, &dir, &hades(), &keyed, now + 2 * DAY + 180, &|_| {});
    let prices = priced.prices.unwrap();
    assert_eq!((prices.deals[0].store.as_str(), prices.credit.matched), ("Steam", Matched::SteamId));

    // How often its article was read, and where its makers take donations: with the rest,
    // and kept with it.
    pages.push(("wikimedia.org/api/rest_v1/metrics/pageviews", fixture!("pageviews_hades.json")));
    pages.push(("raw.githubusercontent.com/ventoy/Ventoy/HEAD/.github/FUNDING.yml", fixture!("funding_ventoy.yml")));
    let web = Web::with(&pages);
    let theirs = Known { repository: Some("https://github.com/ventoy/Ventoy".into()), ..hades() };
    let new = temp("gather-new");
    let found = gather_at(&web, &new, &theirs, &ask, now, &|_| {});
    assert!(found.views.is_some() && !found.funding.as_ref().unwrap().ways.is_empty());
    assert_eq!(kept(&new, &theirs), Some(found));
    let _ = std::fs::remove_dir_all(&new);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_place_left_out_is_not_asked_and_what_it_said_is_gone() {
    let dir = temp("left-out");
    let mut pages: Vec<(&str, &str)> = HADES_PAGES.to_vec();
    pages.push(("protondb.com/api/v1/reports/summaries/1145360.json", fixture!("protondb_hades.json")));
    let ask = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let now = 1_800_000_000;
    let all = gather_at(&Web::with(&pages), &dir, &hades(), &ask, now, &|_| {});
    assert!(all.identity.is_some() && all.about.is_some() && all.proton.is_some());

    // Switched off: gone from what is kept as well, and the others stay.
    let mut shown = all.clone();
    shown.leave_out(&[Section::About]);
    assert!(shown.about.is_none() && shown.identity == all.identity);
    let web = Web::with(&pages);
    let without = Ask { leave_out: vec![Section::About, Section::Proton], ..ask.clone() };
    let some = gather_at(&web, &dir, &hades(), &without, now + 60, &|_| {});
    assert!(some.about.is_none() && some.proton.is_none() && some.identity == all.identity);
    assert_eq!(kept(&dir, &hades()), Some(some));
    // Not when it would be due again either.
    gather_at(&web, &dir, &hades(), &without, now + 30 * DAY, &|_| {});
    assert_eq!((web.asked("wikipedia.org"), web.asked("protondb")), (0, 0));
    assert!(web.asked("wikidata.org") > 0, "the others are");

    // Switched on again it is asked at once.
    let web = Web::with(&pages);
    let back = gather_at(&web, &dir, &hades(), &ask, now + 30 * DAY + 60, &|_| {});
    assert_eq!((back.about, back.proton), (all.about, all.proton));

    // Without Wikidata there is no telling which article is the app's: neither is asked.
    let web = Web::with(&pages);
    let alone = Ask { leave_out: vec![Section::Identity], ..ask };
    let found = gather_at(&web, &dir, &hades(), &alone, now + 60 * DAY, &|_| {});
    assert!(found.identity.is_none() && found.about.is_none() && found.candidates.is_empty());
    assert_eq!((web.asked("wikidata.org"), web.asked("wikipedia.org")), (0, 0));
    assert!(found.proton.is_some(), "by Steam's own number");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn support_does_not_ask_repology_where_that_is_left_out() {
    let web = Web::with(&[
        ("repology.org/tools/project-by", "https://repology.org/api/v1/project/firefox"),
        ("identifiers/repology", fixture!("eol_identifiers_repology.json")),
        ("products/firefox", fixture!("eol_firefox.json")),
    ]);
    let packages = vec![("arch".to_string(), "firefox".to_string())];
    let known = Known { version: "162.0".into(), packages, ..Known::default() };
    assert!(eol::support(&web, &known, &Ids::default(), true).unwrap().is_some());
    assert_eq!(web.asked("repology.org"), 1);
    assert_eq!(eol::support(&web, &known, &Ids::default(), false).unwrap(), None);
    assert_eq!(web.asked("repology.org"), 1, "not asked");
}

/// Switched on again, Repology is asked at once for what it alone can tell, and not only when
/// the look without it is old.
#[test]
fn what_repology_could_have_told_is_looked_for_once_it_is_back() {
    let dir = temp("repology-back");
    let pages = [
        ("repology.org/tools/project-by", "https://repology.org/api/v1/project/firefox"),
        ("identifiers/repology", fixture!("eol_identifiers_repology.json")),
        ("products/firefox", fixture!("eol_firefox.json")),
    ];
    let packages = vec![("arch".to_string(), "firefox".to_string())];
    let known = Known { app: "pacman:firefox".into(), version: "162.0".into(), packages, ..Known::default() };
    let ask = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let off = Ask { leave_out: vec![Section::Newest], ..ask.clone() };
    let now = 1_800_000_000;
    assert!(gather_at(&Web::with(&pages), &dir, &known, &off, now, &|_| {}).support.is_none());
    assert!(gather_at(&Web::with(&pages), &dir, &known, &ask, now + 60, &|_| {}).support.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// An app that only its package leads to is known again as soon as Repology is back, with all
/// that hangs on it. One that has an id of its own is not asked about anew for the switch.
#[test]
fn an_app_known_by_its_package_is_whole_again_once_repology_is_back() {
    let dir = temp("repology-on-off-on");
    let mut pages = vec![
        ("repology.org/tools/project-by", "https://repology.org/api/v1/project/hades"),
        ("haswbstatement%3AP6931%3Dhades", fixture!("wikidata_search_hades.json")),
    ];
    pages.extend(HADES_PAGES);
    // (Its makers have no channel at YouTube: said, and so not asked for again soon.)
    pages.push(("action=wbgetclaims", r#"{"claims":{}}"#));
    pages.push(("wikidata.org", r#"{"search":[],"query":{"search":[]}}"#));
    let packages = vec![("arch".to_string(), "hades".to_string())];
    let known = Known { app: "aur:hades".into(), name: "Hades".into(), packages, ..Known::default() };
    let on = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let off = Ask { leave_out: vec![Section::Newest], ..on.clone() };
    let now = 1_800_000_000;
    let gather = |known: &Known, ask: &Ask, at: u64| {
        let web = Web::with(&pages);
        let meta = gather_at(&web, &dir, known, ask, now + at, &|_| {});
        (meta, web.asked("wikidata.org"))
    };
    let (first, _) = gather(&known, &on, 0);
    assert!(first.identity.is_some() && first.about.is_some());
    let (without, _) = gather(&known, &off, 60);
    assert!(without.identity.is_none() && without.about.is_none());
    assert_eq!(gather(&known, &off, 120).1, 0, "not again and again");
    let (back, _) = gather(&known, &on, 180);
    assert_eq!((back.identity, back.about), (first.identity, first.about));

    assert!(gather(&hades(), &on, 0).1 > 0);
    assert_eq!((gather(&hades(), &off, 60).1, gather(&hades(), &on, 120).1), (0, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// With no id of its own an app is looked up by its package, through Repology: not where
/// that is left out.
#[test]
fn an_app_is_not_looked_up_by_its_package_where_repology_is_left_out() {
    let web = Web::with(&[("repology.org/tools/project-by", "https://repology.org/api/v1/project/firefox")]);
    let packages = vec![("arch".to_string(), "firefox".to_string())];
    let known = Known { app: "pacman:firefox".into(), name: "Firefox".into(), packages, ..Known::default() };
    let _ = wikidata::identify(&web, &known, "en", None, true);
    assert_eq!(web.asked("repology.org"), 1);
    let _ = wikidata::identify(&web, &known, "en", None, false);
    assert_eq!(web.asked("repology.org"), 1, "not asked");
}

#[test]
fn osv_and_github_advisories_are_read_for_the_version_on_offer() {
    let osv = serde_json::from_str(fixture!("osv_curl.json")).unwrap();
    let found = security::read_osv(&osv, Matched::Repository);
    assert_eq!(found.len(), 3);
    let first = &found[0];
    assert_eq!(first.id, "CURL-CVE-2023-38039");
    assert_eq!(first.aliases, ["CVE-2023-38039"]);
    assert_eq!(first.severity, "moderate", "curl's \"Medium\"");
    assert_eq!(first.fixed, "8.3.0", "a version, never the fixing commit");
    assert_eq!(first.credit.link, "https://osv.dev/vulnerability/CURL-CVE-2023-38039");
    let chainguard = serde_json::json!({"vulns": [{"id": "CGA-xxxx-1234", "summary": "no"}]});
    assert!(security::read_osv(&chainguard, Matched::Package).is_empty(), "not for commercial use: left out");
    assert!(security::read_osv(&serde_json::json!({}), Matched::Package).is_empty());

    let github = serde_json::from_str(fixture!("github_advisories_jellyfin.json")).unwrap();
    let ids = |version: &str| -> Vec<String> {
        security::read_github(&github, version, Matched::Repository).into_iter().map(|a| a.id).collect()
    };
    assert_eq!(ids("v10.11.9").len(), 4);
    assert_eq!(ids("10.11.10"), ["GHSA-cf3c-8m59-2vhx", "GHSA-6828-c7cx-hvqm", "GHSA-4vx8-xhc9-qg6x"]);
    assert!(ids("12.0").is_empty());

    assert!(security::within("1.5", ">= 1.0, < 2.3.1"));
    assert!(!security::within("2.3.1", ">= 1.0, < 2.3.1"));
    assert!(security::within("v3.3.6", "<= v3.3.6"));
    assert!(!security::within("whatever", "< 2"), "what cannot be read is not said");
    assert!(!security::within("1.0", ""));
}

#[test]
fn security_is_only_asked_by_a_tag_of_the_projects_own_releases() {
    let web = Web::with(&[("api.osv.dev", r#"{}"#), ("security-advisories", "[]")]);
    let mut known = Known {
        app: "flathub:tv.kodi.Kodi".into(),
        version: "21.3".into(),
        repository: Some("https://github.com/xbmc/xbmc".into()),
        ..Known::default()
    };
    let ids = Ids::of(&known, None);
    assert_eq!(security::check(&web, &known, &ids).unwrap(), None, "21.3 is not xbmc's tag");
    known.app = "github:xbmc/xbmc".into();
    let checked = security::check(&web, &known, &ids).unwrap().unwrap();
    assert_eq!(checked.asked, ["GIT https://github.com/xbmc/xbmc at 21.3"]);
    assert!(checked.advisories.is_empty());
    assert_eq!(web.asked("security-advisories"), 1);
}

#[test]
fn scorecard_keeps_the_checks_a_person_can_use() {
    let card = scorecard::read(fixture!("scorecard_kodi.json"), "xbmc/xbmc", Matched::Repository).unwrap();
    assert_eq!(card.score, 6.4);
    assert_eq!(card.date, "2026-12-07");
    let names: Vec<&str> = card.checks.iter().map(|check| check.name.as_str()).collect();
    assert_eq!(
        names,
        ["Maintained", "Code-Review", "Signed-Releases", "Dangerous-Workflow", "Binary-Artifacts", "Security-Policy"]
    );
    assert_eq!(card.checks[2].score, None, "no releases to sign: does not apply");
    assert_eq!(card.credit.licence, "CDLA-Permissive-2.0");
    let web = Web::default();
    let ids =
        Ids { repository: Some(("https://github.com/x/never-scanned".into(), Matched::Repository)), ..Ids::default() };
    assert_eq!(scorecard::fetch(&web, &ids).unwrap(), None);
}

#[test]
fn fdroids_anti_features_are_read_in_each_way_they_are_written() {
    let found = antifeatures::read(fixture!("fdroid_newpipe.yml"));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "NonFreeNet");
    assert_eq!(found[0].detail, "Depends on Youtube for videos.");
    assert!(found[0].meaning.contains("network service"));

    let listed = "AntiFeatures:\n  - Ads\n  - Tracking\nCategories:\n  - Games\n";
    let ids: Vec<String> = antifeatures::read(listed).into_iter().map(|one| one.id).collect();
    assert_eq!(ids, ["Ads", "Tracking"]);
    let inline = "AntiFeatures: [NonFreeDep]\nLicense: MIT\n";
    assert_eq!(antifeatures::read(inline)[0].id, "NonFreeDep");
    // The newest build's own, and not an older build's.
    let builds = "License: MIT\nBuilds:\n  - versionName: '1'\n    versionCode: 1\n    antifeatures:\n      - KnownVuln\n\n  - versionName: '2'\n    versionCode: 2\n    antifeatures:\n      NonFreeAssets:\n        en-US: The music.\n    gradle:\n      - yes\n\nCurrentVersion: '2'\n";
    let found = antifeatures::read(builds);
    let ids: Vec<&str> = found.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["NonFreeAssets"]);
    assert_eq!(found[0].detail, "The music.");
    assert!(antifeatures::read("License: MIT\n").is_empty());
}

#[test]
fn support_is_said_only_for_a_cycle_the_version_is_in() {
    let firefox = fixture!("eol_firefox.json");
    let support = eol::read(firefox, "162.0.1", Matched::Wikidata).unwrap();
    assert_eq!((support.product.as_str(), support.cycle.as_str(), support.ended), ("Firefox", "162", false));
    assert_eq!(support.ends, "2027-01-12");
    assert_eq!(support.credit.link, "https://endoflife.date/firefox");
    let old = eol::read(firefox, "161.0", Matched::Wikidata).unwrap();
    assert!(old.ended && old.newest_cycle == "162");
    assert_eq!(eol::read(firefox, "1620.1", Matched::Wikidata), None);
    assert_eq!(eol::read(firefox, "99", Matched::Wikidata), None, "a cycle not listed");

    let web = Web::with(&[
        ("identifiers/repology", fixture!("eol_identifiers_repology.json")),
        ("products/firefox", firefox),
    ]);
    let known = Known { version: "162.0".into(), ..Known::default() };
    let ids = Ids { repology: Some(("firefox".into(), Matched::Wikidata)), ..Ids::default() };
    assert_eq!(eol::support(&web, &known, &ids, true).unwrap().unwrap().cycle, "162");
    let ids = Ids { repology: Some(("kodi".into(), Matched::Wikidata)), ..Ids::default() };
    assert_eq!(eol::support(&web, &known, &ids, true).unwrap(), None, "not listed: nothing guessed");
}

#[test]
fn repology_says_the_newest_and_whether_the_apps_own_package_is_behind() {
    let text = fixture!("repology_firefox.json");
    let known = Known { packages: vec![("aur".into(), "firefox-esr".into())], ..Known::default() };
    let newest = repology::read(text, "firefox", &known, Matched::Package).unwrap();
    assert_eq!(newest.version, "162.0");
    assert_eq!(newest.repositories, 10);
    assert_eq!(newest.own_outdated, Some(true), "the AUR's firefox-esr is a legacy line");
    let arch = Known { packages: vec![("arch".into(), "firefox".into())], ..Known::default() };
    assert_eq!(repology::read(text, "firefox", &arch, Matched::Package).unwrap().own_outdated, Some(false));
    let alone = r#"[{"repo":"aur","srcname":"x","version":"1.0","status":"unique"}]"#;
    assert_eq!(repology::read(alone, "x", &Known::default(), Matched::Package), None, "nothing to compare with");

    let web = Web::with(&[("tools/project-by", "https://repology.org/api/v1/project/android%3Anewpipe")]);
    let known = Known { packages: vec![("fdroid".into(), "org.schabi.newpipe".into())], ..Known::default() };
    let found = repology::project(&web, &known, &Ids::default()).unwrap();
    assert_eq!(found, Some(("android:newpipe".to_string(), Matched::Package)));
}

#[test]
fn steamgriddb_is_asked_only_with_the_persons_key_and_credits_the_uploader() {
    let grids = r#"{"success":true,"page":0,"total":2,"limit":50,"data":[{"id":101,"score":5,"style":"alternate","url":"https://cdn2.steamgriddb.com/grid/a.png","thumb":"https://cdn2.steamgriddb.com/thumb/a.jpg","tags":[],"author":{"name":"Somebody","steam64":"76561198000000000","avatar":"https://example.org/a.png"}}]}"#;
    let web = Web::with(&[("/grids/game/4997889", grids), ("/heroes/game/4997889", r#"{"success":true,"data":[]}"#)]);
    let ids = Ids { steamgriddb: Some(("4997889".into(), Matched::Wikidata)), ..Ids::default() };
    assert_eq!(steamgriddb::art(&web, &ids, "").unwrap(), None);
    assert_eq!(web.asked.lock().unwrap().len(), 0, "no key, not asked");
    let art = steamgriddb::art(&web, &ids, "the-key").unwrap().unwrap();
    let poster = art.poster.unwrap();
    assert_eq!(poster.url, "https://cdn2.steamgriddb.com/grid/a.png");
    assert_eq!(poster.credit.by, "Somebody");
    assert_eq!(poster.credit.link, "https://www.steamgriddb.com/grid/101");
    assert!(art.hero.is_none());
    let asked = web.asked.lock().unwrap();
    assert!(asked.iter().all(|url| url.ends_with(" Bearer the-key") && url.contains("nsfw=false")));
}

/// An answer as IsThereAnyDeal's API description has it.
const ITAD_PRICES: &str = r#"[{
    "id": "018d937f-33f0-7200-80fc-87f769196c84",
    "historyLow": {
        "all": {"amount": 6.24, "amountInt": 624, "currency": "EUR"},
        "y1": {"amount": 9.99, "amountInt": 999, "currency": "EUR"},
        "m3": null
    },
    "deals": [{
        "shop": {"id": 61, "name": "Steam"},
        "price": {"amount": 24.5, "amountInt": 2450, "currency": "EUR"},
        "regular": {"amount": 24.5, "amountInt": 2450, "currency": "EUR"},
        "cut": 0, "voucher": null,
        "storeLow": {"amount": 6.24, "amountInt": 624, "currency": "EUR"},
        "flag": null, "drm": [], "platforms": [],
        "timestamp": "2026-01-01T00:00:00+01:00", "expiry": null,
        "url": "https://itad.link/abc/"
    }]
}]"#;

#[test]
fn isthereanydeal_answers_are_read_as_its_api_describes_them() {
    let answer: serde_json::Value = serde_json::from_str(ITAD_PRICES).unwrap();
    let prices = prices::read_itad(&answer, "hades", Matched::SteamId).unwrap();
    assert_eq!(prices.deals[0].link, "https://itad.link/abc/", "its link as it came");
    assert_eq!(prices.deals[0].store_low.as_ref().unwrap().hundredths, 624);
    assert_eq!(prices.lowest_year.unwrap().currency, "EUR");
    assert!(prices.lowest_three_months.is_none());
    assert_eq!(prices.credit.link, "https://isthereanydeal.com/game/hades/info/");
}

#[test]
fn prices_as_stores_word_them_are_read_and_the_lowest_seen_kept() {
    assert_eq!(prices::amount("$9.99"), Some((999, "$".into())));
    assert_eq!(prices::amount("1.299,00 €"), Some((129_900, "€".into())));
    assert_eq!(prices::amount("¥1,980"), Some((198_000, "¥".into())));
    assert_eq!(prices::amount("R$ 59,90"), Some((5990, "R$".into())));
    assert_eq!(prices::amount("Free"), None);

    let dir = temp("seen");
    let file = price_record_file(&dir);
    let day = 86_400;
    prices::note(&file, "steam:1", "$19.99", 20_000 * day).unwrap();
    prices::note(&file, "steam:1", "$9.99", 20_001 * day).unwrap();
    prices::note(&file, "steam:1", "$14.99", 20_001 * day + 60).unwrap();
    prices::note(&file, "steam:1", "Free", 20_002 * day).unwrap();
    prices::note(&file, "steam:1", "$19.99", 20_003 * day).unwrap();
    let seen = prices::seen(&file, "steam:1").unwrap();
    assert_eq!((seen.lowest.as_str(), seen.lowest_on.as_str()), ("$9.99", "2024-10-05"));
    assert_eq!(seen.history.len(), 3, "one a day, the day's lowest");
    assert_eq!(prices::seen(&file, "steam:2"), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A card's game, by its Steam number alone: ProtonDB's tier as its pages write
/// it, and how many reports it rests on, credited under the ODbL.
#[test]
fn protondb_is_asked_by_a_steam_number_alone() {
    let web = Web::with(&[("protondb.com/api/v1/reports/summaries/1145360.json", fixture!("protondb_hades.json"))]);
    let found = protondb::of_steam_game(&web, "1145360").unwrap().expect("reports");
    assert_eq!(protondb::tier_label(&found.tier), "Platinum");
    assert_eq!(found.reports, 765);
    assert_eq!((found.credit.source.as_str(), found.credit.licence.as_str()), ("ProtonDB", ODBL.name));
    assert_eq!(found.credit.link, "https://www.protondb.com/app/1145360");
    assert!(protondb::of_steam_game(&web, "not-a-number").unwrap().is_none());
    assert_eq!(protondb::tier_label("unheard-of"), "");
    assert_eq!(protondb::tier_label("pending"), "", "too few reports to say");
}

#[test]
fn a_project_says_itself_where_it_takes_money() {
    let ids = |code: &str| Ids { repository: Some((code.to_string(), Matched::Repository)), ..Ids::default() };
    // Ventoy's own file: GitHub's example filled in, most of it left empty with its notes.
    let web = Web::with(&[("ventoy/Ventoy/HEAD/.github/FUNDING.yml", fixture!("funding_ventoy.yml"))]);
    let found = funding::fetch(&web, &ids("https://github.com/ventoy/Ventoy")).unwrap().unwrap();
    let ways: Vec<_> = found.ways.iter().map(|way| (way.place.as_str(), way.link.as_str())).collect();
    assert_eq!(
        ways,
        [
            ("Liberapay", "https://liberapay.com/Ventoy"),
            ("Open Collective", "https://opencollective.com/ventoy"),
            ("PayPal", "https://www.paypal.me/ventoy"),
            ("ventoy.net", "https://www.ventoy.net/en/donation.html"),
        ]
    );
    assert_eq!(found.credit.link, "https://github.com/ventoy/Ventoy/blob/HEAD/.github/FUNDING.yml");

    // A project without one: its owner's stands for all of theirs. (Godot's.)
    let web = Web::with(&[("godotengine/.github/HEAD/FUNDING.yml", "custom: https://fund.godotengine.org/\n")]);
    let found = funding::fetch(&web, &ids("https://github.com/godotengine/godot")).unwrap().unwrap();
    assert_eq!(found.ways[0].link, "https://fund.godotengine.org/");
    assert_eq!(web.asked("FUNDING.yml"), 3);

    // Nobody says anything, or not on GitHub: nothing, and nothing asked in vain.
    let web = Web::default();
    assert_eq!(funding::fetch(&web, &ids("https://github.com/a/b")).unwrap(), None);
    assert_eq!(funding::fetch(&web, &ids("https://gitlab.com/a/b")).unwrap(), None);
    assert_eq!(web.asked("gitlab"), 0);
    // Out of reach is not "it takes none".
    let web = Web { down: vec!["raw.githubusercontent.com".into()], ..Web::default() };
    assert!(funding::fetch(&web, &ids("https://github.com/a/b")).is_err());
}

#[test]
fn a_funding_file_leads_nowhere_but_to_the_places_it_names() {
    let links = |text: &str| funding::read(text).into_iter().map(|way| way.link).collect::<Vec<_>>();
    assert_eq!(links("github: [one, 'two']\n"), ["https://github.com/sponsors/one", "https://github.com/sponsors/two"]);
    assert_eq!(links("github:\n  - one\n  - two # both\n").len(), 2);
    assert_eq!(links("tidelift: npm/babel\nthanks_dev: u/gh/ann\n").len(), 2);
    assert_eq!(links("custom: www.paypal.me/ann\n"), ["https://www.paypal.me/ann"]);
    assert_eq!(links("custom: ['https://a.example/#give', \"https://b.example\"]\n").len(), 2);
    // Not an account's name, not https, made to be misread, or a place nobody knows.
    for bad in [
        "github: ../../evil\n",
        "patreon: a b\n",
        "ko_fi: x?y=z\n",
        "custom: http://plain.example\n",
        "custom: javascript:alert(1)\n",
        "custom: https://paypal.com@evil.example/\n",
        "custom: file:///etc/passwd\n",
        "bank: 12345\n",
        "github: {a: b}\n",
        "- github\n",
        "",
    ] {
        assert!(links(bad).is_empty(), "{bad}");
    }
    let many: String = (0..20).map(|n| format!("  - https://{n}.example\n")).collect();
    assert_eq!(links(&format!("custom:\n{many}")).len(), 6);
}

#[test]
fn an_articles_views_are_those_of_the_last_whole_month() {
    // 2026-12-29: December is still being counted, and the service says so far how many.
    const NOW: u64 = 1_798_530_000;
    let web = Web::with(&[("wikimedia.org/api/rest_v1/metrics/pageviews", fixture!("pageviews_hades.json"))]);
    let identity = wikidata::identify(&Web::with(&HADES_PAGES), &hades(), "en", None, true).unwrap().identity.unwrap();
    let views = pageviews::fetch(&web, &identity, "de", NOW).unwrap().unwrap();
    assert_eq!((views.views, views.month.as_str(), views.language.as_str()), (22_992, "2026-11", "en"));
    assert_eq!(views.credit.licence, "CC0 1.0");
    let asked = web.asked.lock().unwrap()[0].clone();
    assert!(
        asked.contains("/en.wikipedia/all-access/user/Hades_%28video_game%29/monthly/2026100100/2026112800"),
        "{asked}"
    );
    // In January the month before is another year's.
    assert_eq!(pageviews::last_month(NOW + 5 * 86_400), "2026-12");
    let _ = pageviews::fetch(&web, &identity, "de", NOW + 5 * 86_400);
    assert!(web.asked.lock().unwrap()[1].contains("/monthly/2026110100/2026122800"));
    // An article nobody counted, or an app without one.
    assert_eq!(pageviews::fetch(&Web::default(), &identity, "en", NOW).unwrap(), None);
    let bare = wikidata::Identity { wikipedia: Default::default(), ..identity };
    assert_eq!(pageviews::fetch(&web, &bare, "en", NOW).unwrap(), None);
}

#[test]
fn a_funding_file_made_to_be_misread_or_to_take_forever_names_nothing() {
    let ways = |text: &str| funding::read(text).into_iter().map(|way| way.place).collect::<Vec<_>>();
    // In Cyrillic letters, and the same as a browser would write it.
    assert!(ways("custom: https://\u{440}\u{430}\u{443}\u{440}al.com/x\n").is_empty());
    assert!(ways("custom: https://xn--l-7sba6dbr.com/x\n").is_empty());
    assert_eq!(ways("custom: https://paypal.com/x\n"), ["PayPal"]);
    // Far longer than any such file is.
    assert!(ways(&format!("ko_fi: kettle\n{}", "# note\n".repeat(3000))).is_empty());
    // A text in quotes that never ends, over a hundred thousand lines.
    let endless = format!("custom: \"x\n{}", "  a b\n".repeat(100_000));
    let begun = std::time::Instant::now();
    assert!(ways(&endless).is_empty());
    crate::appstream::yaml::read(&endless);
    assert!(begun.elapsed().as_secs() < 5, "{:?}", begun.elapsed());
    assert_eq!(ways(&format!("github: [{}]\n", "ab, cd, ef, gh, ij, kl, mn, op")).len(), 6);
}

/// Does It ARM's list: real lines of it, and as many more as make it long enough.
fn arm_list() -> String {
    let more = (0..300)
        .map(|n| format!("* [Filler {n}](https://filler{n}.example/) - ✅ Yes, Native Apple Silicon Support\n"));
    format!("{}{}", fixture!("doesitarm.md"), more.collect::<String>())
}

#[test]
fn how_an_app_runs_on_apples_chips_is_read_from_the_line_that_is_surely_its_own() {
    use arm::Runs::*;
    let dir = temp("arm");
    let web = Web::with(&[(arm::LIST, &arm_list())]);
    let ask = |known: &Known| {
        let ids = Ids::of(known, None);
        arm::report(&web, &dir, known, &ids, None, 1_800_000_000).unwrap()
    };
    let said = |known: &Known| ask(known).map(|report| (report.runs, report.credit.matched));
    let app = |name: &str| Known { name: name.into(), ..Known::default() };
    let at = |name: &str, site: &str| Known { website: Some(site.into()), ..app(name) };
    let by = |name: &str, maker: &str| Known { developer: maker.into(), ..app(name) };

    let bbedit = ask(&at("BBEdit", "https://barebones.com/products/bbedit/")).unwrap();
    assert_eq!((bbedit.runs, bbedit.since.as_str()), (Native, "13.5"));
    assert_eq!(bbedit.said, "Yes, full native support as of v13.5");
    let credit = &bbedit.credit;
    assert_eq!((credit.source.as_str(), credit.licence.as_str()), ("Does It ARM", "CC BY 4.0"));
    assert_eq!((credit.by.as_str(), credit.matched), ("Sam Carlton and contributors", Matched::NameAndWebsite));

    // By its Homebrew cask, whatever it is called there.
    let cask = Known { packages: vec![("homebrew_casks".into(), "sunsama".into())], ..app("Another Name") };
    assert_eq!(said(&cask).map(|(_, how)| how), Some(Matched::Package));
    let elsewhere = Known { packages: vec![("aur".into(), "sunsama".into())], ..app("Another Name") };
    assert_eq!(said(&elsewhere), None);
    // By its code.
    let code = |url: &str| Known { repository: Some(url.into()), ..app("Another Name") };
    assert_eq!(said(&code("https://github.com/mattdavo/Yippy")).map(|(_, how)| how), Some(Matched::Repository));
    assert_eq!(said(&code("https://github.com/somebody/Yippy")), None, "a fork is not the original");
    // By its Steam id, with the name, as a line may link to any game.
    let game = |name: &str, id: &str| Known { steam: Some(id.into()), ..app(name) };
    assert_eq!(said(&game("Day of the Tentacle: Remastered", "388210")), Some((Rosetta, Matched::SteamId)));
    assert_eq!(said(&game("Another Name", "388210")), None);
    assert_eq!(said(&game("Day of the Tentacle: Remastered", "38821")), None);
    // By its name and whose site the line links to.
    assert_eq!(said(&by("Dreamweaver", "Adobe Inc.")), Some((Native, Matched::NameAndDeveloper)));

    // Never by its name alone, nor with a site or maker that is another's.
    assert_eq!(said(&app("BBEdit")), None);
    assert_eq!(said(&at("BBEdit", "https://notbarebones.com/")), None);
    assert_eq!(said(&at("BBEdit Lite", "https://barebones.com/")), None);
    assert_eq!(said(&by("Dreamweaver", "Somebody Else")), None);
    // Both have a page at the App Store, as every app there.
    assert_eq!(said(&at("2048 Game", "https://apps.apple.com/us/app/other/id1")), None);
    assert_eq!(said(&by("2048 Game", "Apple")), None);

    // Not supported "yet", in a list that is years old in places: the words say so.
    let chuzzle = ask(&at("Chuzzle", "https://www.raptisoft.com/")).unwrap();
    assert_eq!((chuzzle.runs, chuzzle.since.as_str()), (ReportedNot, ""));
    assert!(chuzzle.runs.describe().contains("may be old"));
    // What is not known, or runs only beside Windows in a virtual machine, says nothing.
    assert_eq!(said(&at("Dicey Dungeons", "https://diceydungeons.com/")), None);
    assert_eq!(said(&by("Dicey Dungeons", "Dicey Dungeons")), None);
    assert_eq!(said(&by("Xbox Game Pass for PC", "Xbox")), None);
    assert_eq!(said(&at("Genshin Impact", "https://genshin.hoyoverse.com/")), None, "no Mac version is not a chip");
    // The version of the native one, not of the one before it.
    assert_eq!(ask(&by("Dorico", "Steinberg")).unwrap().since, "4");

    assert_eq!(web.asked("doesitarm"), 1, "the list is kept from one app to the next");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn does_it_arm_is_asked_only_where_it_matters_and_only_after_days() {
    let dir = temp("arm-when");
    let list = arm_list();
    let pages = [(arm::LIST, list.as_str())];
    let known = |app: &str| Known {
        app: app.into(),
        name: "Yippy".into(),
        repository: Some("https://github.com/mattDavo/Yippy".into()),
        ..Known::default()
    };
    let elsewhere = Ask { choices: dir.join("choices.json"), price_record: dir.join("seen.json"), ..Ask::default() };
    let wanted = Ask { apple_chips: true, ..elsewhere.clone() };
    let now = 1_800_000_000;
    let gathered = |web: &Web, app: &str, ask: &Ask, now: u64| {
        gather_at(web, &dir, &known(app), ask, now, &|_| {}).apple_chips.map(|report| report.runs)
    };
    let web = Web::with(&pages);
    assert_eq!(gathered(&web, "a", &elsewhere, now), None);
    assert_eq!(web.asked("doesitarm"), 0);
    assert_eq!(gathered(&web, "a", &wanted, now), Some(arm::Runs::Rosetta));
    // A second app is found in the same list, and it is there again when the first is due.
    assert_eq!(gathered(&web, "b", &wanted, now + DAY), Some(arm::Runs::Rosetta));
    assert_eq!(gathered(&web, "a", &wanted, now + 3 * DAY), Some(arm::Runs::Rosetta));
    assert_eq!(web.asked("doesitarm"), 1);
    assert_eq!(gathered(&web, "b", &wanted, now + 4 * DAY), Some(arm::Runs::Rosetta));
    assert_eq!(web.asked("doesitarm"), 2);
    // A page that is not the list any more takes nothing away, on disk or on the page.
    let other = Web::with(&[(arm::LIST, "# Moved\n* [Yippy](https://github.com/mattDavo/Yippy) - 🚫 No")]);
    assert_eq!(gathered(&other, "b", &wanted, now + 9 * DAY), Some(arm::Runs::Rosetta));
    assert_eq!(other.asked("doesitarm"), 1);
    // Not wanted any more: gone from the page.
    assert_eq!(gathered(&web, "a", &elsewhere, now + 9 * DAY), None);
    // Kept by an older version, without any of this: still read.
    assert!(serde_json::from_str::<Meta>(r#"{"candidates":[]}"#).unwrap().apple_chips.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
