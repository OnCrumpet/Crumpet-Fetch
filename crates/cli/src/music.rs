//! `crumpet-fetch music`: artists, albums and songs, as a client's pages of them would show
//! them. Nothing is played: each is opened at a music service.

use crumpet_fetch::http::Http;
use crumpet_fetch::music::front::{self, At, Card, Opens, Row, Theirs};
use crumpet_fetch::music::services::Leads;
use crumpet_fetch::music::{self, about, services, Ask, Id, List, CREDITS};
use crumpet_fetch::parental::Policy;
use std::path::Path;

pub fn run(
    http: &dyn Http,
    cache: &Path,
    country: &str,
    language: &str,
    policy: Policy,
    args: &[String],
) -> Result<(), String> {
    let mut ask = Ask::new(language, country, cache.join("music"));
    if let Ok(from) = std::env::var("MUSIC_LIST") {
        ask.from = from;
    }
    let theirs = Theirs { policy, ..Theirs::default() };
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let list = || music::load(http, &ask).map_err(|e| e.to_string());
    match words.as_slice() {
        [] => {
            for service in services::ALL {
                println!("{:<16} {:<16} {}", service.id, service.name, service.front);
            }
            return Ok(());
        }
        ["front"] => rows(&list()?, &theirs, front::rows(&theirs), 8),
        ["find", words @ ..] if !words.is_empty() => {
            rows(&list()?, &theirs, front::found(&theirs, &words.join(" ")), 5)
        }
        ["show", id] => {
            let id = Id::parse(id).ok_or_else(|| format!("\"{id}\" is not an id of MusicBrainz's"))?;
            page(http, &list()?, &theirs, &ask, id)?;
        }
        _ => return Err("music, music front, music find <words> or music show <id>".into()),
    }
    println!();
    for (words, link) in CREDITS {
        println!("{words} {link}");
    }
    Ok(())
}

fn rows(list: &List, theirs: &Theirs, rows: Vec<Row>, most: usize) {
    for row in rows {
        println!("{}", row.title());
        let shown = row.read(list, theirs);
        shown.cards.iter().take(most).for_each(card);
        if shown.cards.is_empty() {
            println!("    -");
        }
    }
}

fn card(card: &Card) {
    let id = match &card.opens {
        Opens::Artist(id) | Opens::Album(id) => id.to_string(),
        Opens::Own(address) => address.clone(),
    };
    let year = card.year.map(|year| format!(" ({year})")).unwrap_or_default();
    let by = if card.by.is_empty() { String::new() } else { format!(", {}", card.by) };
    let kind = card.kind.map(|kind| format!(", {}", kind.label())).unwrap_or_default();
    println!("    {id}  {}{year}{by}{kind}", card.name);
}

fn page(http: &dyn Http, list: &List, theirs: &Theirs, ask: &Ask, id: Id) -> Result<(), String> {
    if let Some(page) = front::artist(list, theirs, ask, id) {
        println!("{}\n", page.artist.name);
        more(about::artist(http, ask, &page.artist.pages));
        at(&page.at);
        println!("Songs");
        page.songs.iter().for_each(card);
        println!("Albums");
        page.albums.iter().for_each(card);
        return Ok(());
    }
    let page = front::album(list, theirs, ask, id).ok_or("The list has no such artist or album.")?;
    println!("{}, {}\n{}, {}\n", page.album.name, page.album.by, page.album.kind.label(), page.album.released);
    more(about::album(http, ask, &page.album.pages));
    at(&page.at);
    match front::songs(http, theirs, ask, id) {
        Ok(songs) => {
            for song in songs {
                let seconds = song.seconds.map(|all| format!("{}:{:02}", all / 60, all % 60)).unwrap_or_default();
                let by = if song.by.is_empty() { String::new() } else { format!(", {}", song.by) };
                println!("    {}-{:02} {}{by} {seconds}", song.disc, song.number, song.name);
            }
        }
        Err(e) => println!("Its songs could not be read: {e}"),
    }
    Ok(())
}

fn more(more: crumpet_fetch::error::Result<about::More>) {
    match more {
        Ok(more) => {
            if let Some(about) = more.about {
                println!("{}\n({}, {})\n", about.text, about.credit.source, about.credit.link);
            }
            if !more.genres.is_empty() {
                println!("{}", more.genres.join(", "));
            }
            if let Some(portrait) = more.portrait {
                println!("{}\n({})", portrait.url, portrait.credit());
            }
        }
        Err(e) => println!("Nothing more could be read: {e}"),
    }
}

fn at(all: &[At]) {
    println!();
    for at in all {
        let button = match at.way.leads {
            Leads::Title => "Open in",
            Leads::Search => "Search on",
            Leads::Front | Leads::List => "Go to",
        };
        println!("{button} {}: {}", at.service.name, at.way.url);
    }
    println!();
}
