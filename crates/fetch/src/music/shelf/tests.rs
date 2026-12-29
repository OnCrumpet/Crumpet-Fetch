use super::*;
use crate::error::Error;
use crate::music::Pages;
use std::cell::Cell;
use std::sync::Mutex;

const GROUP: &str = "dd306503-3133-51f8-ad32-b878015dfa0c";
const OTHER: &str = "48edcd5a-418c-52ea-811b-e2d26093a81d";
const SINGER: &str = "8620b698-4a57-5202-9457-861617673396";

fn id(text: &str) -> Id {
    Id::parse(text).unwrap()
}

/// An album of the list.
fn ours(name: &str, by: &str, year: u16) -> Album {
    Album {
        place: 0,
        id: id(GROUP),
        name: name.into(),
        by: by.into(),
        artists: Vec::new(),
        released: if year == 0 { String::new() } else { format!("{year}-02-26") },
        kind: Kind::Album,
        listeners: 1,
        pages: Pages::default(),
    }
}

fn artist(name: &str) -> Artist {
    Artist {
        place: 0,
        id: id(SINGER),
        name: name.into(),
        group: true,
        since: None,
        listeners: 1,
        pages: Pages::default(),
    }
}

/// An album on the server that it knows no id of.
fn theirs(name: &str, by: &str, year: u16) -> Item {
    Item {
        key: format!("{name}{year}").bytes().filter(u8::is_ascii_alphanumeric).map(char::from).collect(),
        name: name.into(),
        by: by.into(),
        year: (year > 0).then_some(year),
        songs: Some(10),
        ..Item::default()
    }
}

fn shelf(albums: Vec<Item>) -> Shelf {
    Shelf {
        software: Software::Jellyfin,
        server: "abc".into(),
        user: "me".into(),
        name: "Home".into(),
        address: "http://nas:8096".into(),
        artists: Vec::new(),
        albums,
        read: 1,
    }
}

/// Is this one album of the server's taken for this one of the list's?
fn same(album: Album, item: Item) -> bool {
    shelf(vec![item]).album(&album).is_some()
}

#[test]
fn an_album_is_known_by_its_id_and_never_by_another_ones() {
    let mut item = theirs("Something else", "Nobody", 1970);
    item.ids.group = Some(id(GROUP));
    item.songs = Some(1);
    assert!(same(ours("Paper Boats", "The Lantern Choir", 2001), item));

    let mut item = theirs("Paper Boats", "The Lantern Choir", 2001);
    item.ids.group = Some(id(OTHER));
    assert!(!same(ours("Paper Boats", "The Lantern Choir", 2001), item));

    // An edition's id is no group's: the list does not have it, so the name decides.
    let mut item = theirs("Paper Boats", "The Lantern Choir", 2001);
    item.ids.release = Some(id(OTHER));
    assert!(same(ours("Paper Boats", "The Lantern Choir", 2001), item));
}

#[test]
fn an_album_is_never_taken_by_its_name_alone() {
    let hits = || {
        let mut hits = ours("Greatest Hits", "Ada Fern", 2011);
        hits.kind = Kind::Compilation;
        hits
    };
    assert!(same(hits(), theirs("Greatest Hits", "Ada Fern", 2011)));
    assert!(!same(hits(), theirs("Greatest Hits", "Tin Harbour", 2011)));
    assert!(!same(hits(), theirs("Greatest Hits", "", 2011)));
    // A second one of theirs, and one that may be either.
    assert!(!same(hits(), theirs("Greatest Hits", "Ada Fern", 2019)));
    assert!(!same(hits(), theirs("Greatest Hits", "Ada Fern", 0)));
    // Nobody said who made ours either.
    assert!(!same(ours("Greatest Hits", "", 2011), theirs("Greatest Hits", "", 2011)));
}

#[test]
fn an_edition_is_the_album_and_another_recording_is_not() {
    for name in [
        "Paper Boats (Remastered)",
        "Paper Boats [Deluxe Edition]",
        "Paper Boats (20th Anniversary Edition) [2021 Remaster]",
        "Paper Boats - Remastered 2021",
        "PAPER BOATS (Collector's Edition)",
        "Paper Boats (Disc 1)",
    ] {
        assert!(
            same(ours("Paper Boats", "The Lantern Choir", 2001), theirs(name, "The Lantern Choir", 2021)),
            "{name}"
        );
    }
    for name in [
        "Paper Boats (Live)",
        "Paper Boats (Lantern's Version)",
        "Paper Boats - Acoustic Version",
        "Paper Boats (Remixes) [Deluxe Edition]",
        "Paper Boats (Deluxe",
        "Paper Boats 2",
        "(Deluxe Edition)",
    ] {
        assert!(
            !same(ours("Paper Boats", "The Lantern Choir", 2001), theirs(name, "The Lantern Choir", 2021)),
            "{name}"
        );
    }
    // The plain one is offered before another edition.
    let both = shelf(vec![
        theirs("Paper Boats (Deluxe Edition)", "The Lantern Choir", 2001),
        theirs("Paper Boats", "The Lantern Choir", 2001),
    ]);
    assert_eq!(both.album(&ours("Paper Boats", "The Lantern Choir", 2001)).unwrap().name, "Paper Boats");
}

#[test]
fn the_year_must_not_speak_against_it() {
    let boats = || ours("Paper Boats", "The Lantern Choir", 2001);
    let there = |year| theirs("Paper Boats", "The Lantern Choir", year);
    // Bought around New Year, a later edition, and nobody knows.
    assert!(
        same(boats(), there(2000))
            && same(boats(), there(2002))
            && same(boats(), there(2021))
            && same(boats(), there(0))
    );
    assert!(same(ours("Paper Boats", "The Lantern Choir", 0), there(1990)));
    // From before it was made.
    assert!(!same(boats(), there(1990)));
}

#[test]
fn of_albums_called_like_the_artist_only_the_years_own_is_meant() {
    let there = shelf(vec![
        theirs("The Lantern Choir", "Lantern Choir", 2008),
        theirs("The Lantern Choir", "The Lantern Choir", 1999),
    ]);
    let find = |year| there.album(&ours("The Lantern Choir", "The Lantern Choir", year)).and_then(|item| item.year);
    assert_eq!((find(1999), find(2008)), (Some(1999), Some(2008)));
    assert_eq!((find(1995), find(2003), find(0)), (None, None, None));
    assert!(!same(ours("Lantern Choir", "Lantern Choir", 1999), theirs("Lantern Choir", "Lantern Choir", 0)));
}

#[test]
fn a_compilation_by_various_artists_needs_its_year() {
    let hits = || ours("Harbour Sounds", "Various Artists", 2005);
    assert!(same(hits(), theirs("Harbour Sounds", "Various Artists", 2005)));
    assert!(
        same(hits(), theirs("Harbour Sounds", "Various", 2005)) && same(hits(), theirs("Harbour Sounds", "VA", 2005))
    );
    assert!(!same(hits(), theirs("Harbour Sounds", "Various Artists", 2009)));
    assert!(!same(hits(), theirs("Harbour Sounds", "Various Artists", 0)));
    assert!(!same(hits(), theirs("Harbour Sounds", "Ada Fern", 2005)));
}

#[test]
fn a_single_is_not_the_album_it_is_from() {
    let there = |songs| Item { songs, ..theirs("Paper Boats", "The Lantern Choir", 2001) };
    let single = || Album { kind: Kind::Single, ..ours("Paper Boats", "The Lantern Choir", 2001) };
    let album = || ours("Paper Boats", "The Lantern Choir", 2001);
    assert!(!same(album(), there(Some(2))) && same(album(), there(Some(3))) && same(album(), there(None)));
    assert!(same(single(), there(Some(2))) && !same(single(), there(Some(10))) && !same(single(), there(None)));
    // As Apple names them.
    let bought = || Item { songs: Some(1), ..theirs("Paper Boats - Single", "The Lantern Choir", 2001) };
    assert!(same(single(), bought()) && !same(album(), Item { songs: Some(5), ..bought() }));
    // Of two that fit, the one with more of it.
    let both = shelf(vec![there(Some(4)), Item { key: "whole".into(), ..there(Some(10)) }]);
    assert_eq!(both.album(&album()).unwrap().key, "whole");
}

#[test]
fn names_are_the_same_however_they_are_written() {
    let by =
        |ours_by: &str, theirs_by: &str| same(ours("Two Rivers", ours_by, 2012), theirs("Two Rivers", theirs_by, 2012));
    assert!(
        by("Ada Fern & Tin Harbour", "Ada Fern and Tin Harbour")
            && by("Ada Fern & Tin Harbour", "Ada Fern, Tin Harbour")
    );
    assert!(by("Ada Fern feat. Tin Harbour", "Ada Fern") && by("Ada Fern", "ADA FERN ft. Tin Harbour"));
    assert!(by("The Lantern Choir", "Lantern Choir") && by("Sölvi Ránsson", "Solvi Ransson"));
    assert!(!by("Ada Fern", "Ada Fernley") && !by("Ada Fern", "Tin Harbour") && !by("Ada Fern", "The"));
    // Names of marks alone are told apart too.
    assert!(same(ours("( )", "!!", 2010), theirs("()", "!!", 2010)));
    assert!(same(ours("+", "!!", 2010), theirs("+ (Deluxe Edition)", "!!", 2010)));
    assert!(!same(ours("( )", "!!", 2010), theirs("+", "!!", 2010)));
    assert!(same(ours("& Oars", "Ada Fern", 2010), theirs("And Oars", "Ada Fern", 2010)));
    assert!(same(ours("Uber Wasser", "Ada Fern", 2010), theirs("Über Wasser", "Ada Fern", 2010)));
    assert!(!same(ours("( )", "!!", 2010), theirs("( )", "??", 2010)));
}

#[test]
fn an_artist_is_known_by_the_id_and_by_name_only_without_one() {
    let one = |name: &str, ids: &[&str]| Item {
        key: format!("k{}", name.len()),
        name: name.into(),
        ids: Ids { artists: ids.iter().map(|text| id(text)).collect(), ..Ids::default() },
        ..Item::default()
    };
    let find = |items: Vec<Item>, name: &str| {
        Shelf { artists: items, ..shelf(Vec::new()) }.artist(&artist(name)).map(|item| item.name.clone())
    };
    let there = || vec![one("Lantern Choir", &[]), one("Der Laternenchor", &[SINGER])];
    assert_eq!(find(there(), "The Lantern Choir").as_deref(), Some("Der Laternenchor"));
    assert_eq!(find(vec![one("Lantern Choir", &[])], "The Lantern Choir").as_deref(), Some("Lantern Choir"));
    assert_eq!(find(vec![one("The Lantern Choir", &[OTHER])], "The Lantern Choir"), None);
    assert_eq!(find(vec![one("??", &[])], "!!"), None);
}

/// A server of `many` albums, which sends no more than `at_once` of them.
struct Many {
    many: usize,
    at_once: usize,
    /// What it says of how many there are.
    counts: fn(usize) -> Option<usize>,
    asked: Mutex<Vec<String>>,
}

fn number(url: &str, name: &str) -> usize {
    let rest = url.split_once(name).unwrap().1;
    rest.split('&').next().unwrap().parse().unwrap()
}

impl Http for Many {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn get_signed(&self, url: &str, _: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        let many = if url.contains("MusicAlbum") { self.many } else { 0 };
        let (start, limit) = (number(url, "StartIndex="), number(url, "&Limit="));
        let items: Vec<_> = (start..many.min(start + limit.min(self.at_once)))
            .map(|at| serde_json::json!({ "Id": format!("a{at}"), "Name": format!("Row {at}"), "Type": "MusicAlbum" }))
            .collect();
        let mut answer = serde_json::json!({ "Items": items });
        if let Some(all) = (self.counts)(many) {
            answer["TotalRecordCount"] = all.into();
        }
        Ok(answer.to_string())
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

fn server(software: Software) -> Server {
    Server {
        software,
        id: "abc".into(),
        name: "Home".into(),
        address: "http://nas:8096".into(),
        user: "me".into(),
        who: "Me".into(),
        token: "s3cr3tkey".into(),
        device: "device".into(),
    }
}

#[test]
fn a_large_library_comes_whole_in_pages() {
    let read_from = |many, at_once, counts: fn(usize) -> Option<usize>| {
        let http = Many { many, at_once, counts, asked: Mutex::default() };
        let shelf = read(&http, &server(Software::Jellyfin)).unwrap();
        (shelf.albums.len(), http.asked.into_inner().unwrap().len())
    };
    // (One question is for the artists.)
    assert_eq!(read_from(1200, 500, Some), (1200, 1 + 3));
    assert_eq!(read_from(1000, 500, Some), (1000, 1 + 2));
    // A server that sends fewer at once than it was asked for.
    assert_eq!(read_from(450, 100, Some), (450, 1 + 5));
    // One that does not count, and one that says nought instead.
    assert_eq!(read_from(1200, 500, |_| None), (1200, 1 + 3));
    assert_eq!(read_from(1200, 500, |_| Some(0)), (1200, 1 + 3));
    assert_eq!(read_from(0, 500, Some), (0, 2));
}

#[test]
fn a_server_that_sends_the_same_page_again_and_again_is_not_asked_for_ever() {
    let asked = Cell::new(0);
    let found = whole(|_| {
        asked.set(asked.get() + 1);
        let items = (0..500).map(|at| theirs(&format!("Row {at}"), "Ada Fern", 2001)).collect();
        Ok(Page { items, sent: 500, all: Some(1_000_000) })
    });
    assert_eq!((found.unwrap().len(), asked.get()), (500, 2));
}

/// Answers by what is in the address, or fails as told.
struct Said(Vec<(&'static str, &'static str)>, fn(&str) -> Error);

impl Http for Said {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn get_signed(&self, url: &str, _: &str) -> Result<String> {
        let found = self.0.iter().find(|(part, _)| url.contains(part));
        found.map(|(_, answer)| answer.to_string()).ok_or_else(|| (self.1)(url))
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

#[test]
fn what_goes_wrong_is_told_without_the_key() {
    let fails: [fn(&str) -> Error; 4] = [
        |url| Error::Network(format!("{url} timed out")),
        |url| Error::Status { code: 500, url: url.into() },
        |url| Error::Status { code: 401, url: url.into() },
        |url| Error::Parse(format!("{url} is odd")),
    ];
    for software in Software::ALL {
        for fail in fails {
            let e = read(&Said(Vec::new(), fail), &server(software)).unwrap_err();
            let told = format!("{e} {e:?} {:?}", e.told("Music"));
            assert!(!told.contains("s3cr3tkey"), "{told}");
            assert!(told.contains("Home") || told.contains("nas"), "{told}");
        }
    }
    let gone = read(&Said(Vec::new(), fails[0]), &server(Software::Plex)).unwrap_err();
    assert_eq!(gone.to_string(), "Home could not be reached. It may be off, or on another network.");
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("crumpet-music-shelf-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

#[test]
fn the_list_is_kept_beside_the_movies_and_forgotten_alone() {
    let folder = folder("kept");
    let server = server(Software::Jellyfin);
    let movies = crate::watch::shelf::Shelf {
        software: server.software,
        server: server.id.clone(),
        user: server.user.clone(),
        name: server.name.clone(),
        address: server.address.clone(),
        items: Vec::new(),
        read: 1,
    };
    let mut item = theirs("Paper Boats", "The Lantern Choir", 2001);
    item.ids = Ids { group: Some(id(GROUP)), release: Some(id(OTHER)), artists: vec![id(SINGER)] };
    let music = shelf(vec![item, theirs("No Year", "", 0)]);
    movies.keep(&folder).unwrap();
    music.keep(&folder).unwrap();
    assert_eq!(Shelf::kept(&folder, &server).as_ref(), Some(&music));
    assert_eq!(crate::watch::shelf::Shelf::kept(&folder, &server).as_ref(), Some(&movies));
    // Another account on the same server has another list.
    assert_eq!(Shelf::kept(&folder, &Server { user: "you".into(), ..server.clone() }), None);

    Shelf::forget(&folder, &server).unwrap();
    assert_eq!(Shelf::kept(&folder, &server), None);
    assert!(crate::watch::shelf::Shelf::kept(&folder, &server).is_some());
    Shelf::forget(&folder, &server).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
#[ignore]
fn speed() {
    let albums: Vec<Item> = (0..100_000)
        .map(|at| {
            theirs(
                &format!("{}ow of things {at}", char::from(b'A' + (at % 26) as u8)),
                &format!("The Filler {}", at / 9),
                1960 + (at % 60) as u16,
            )
        })
        .collect();
    let there = shelf(albums);
    let t = std::time::Instant::now();
    for at in 0..20 {
        assert!(there.album(&ours(&format!("Row nothing {at}"), "The Filler 9", 1965)).is_none());
    }
    println!("{:?} each; {} bytes", t.elapsed() / 20, serde_json::to_vec(&there).unwrap().len());
}
