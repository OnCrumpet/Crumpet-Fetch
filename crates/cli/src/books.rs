//! `crumpet-fetch books`: books, audiobooks, manga and webcomics, as a client's pages of
//! them would show them.

use crumpet_fetch::books::{
    self, following, front, mangaupdates, opds, webtoon, Ask, BookId, Details, Kind, Page, Place, Title,
};
use crumpet_fetch::http::Http;
use crumpet_fetch::parental::Policy;
use crumpet_fetch_accounts::{book_server, secrets};
use std::path::Path;

pub fn run(
    http: &dyn Http,
    cache: &Path,
    config: &Path,
    language: &str,
    policy: Policy,
    args: &[String],
) -> Result<(), String> {
    let ask = Ask {
        key: std::env::var("HARDCOVER_KEY").unwrap_or_default(),
        language: language.to_string(),
        policy,
        cache: cache.join("books"),
        off: Vec::new(),
        made_up: false,
    };
    let files = front::Files::beside(&config.join("library.json"), cache);
    let ask = Ask { off: front::Choices::open(&files.choices).map_err(|e| e.to_string())?.off, ..ask };
    let file = files.following.clone();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let kind = |word: &str| match word {
        "books" => Some(Kind::Book),
        "audiobooks" => Some(Kind::Audiobook),
        "comics" => Some(Kind::Comic),
        _ => None,
    };
    let said = |e: crumpet_fetch::Error| e.to_string();
    match words.as_slice() {
        [] => {
            let followed = following::all(&file).map_err(said)?;
            for row in front::rows(&ask, &[], &followed) {
                show(&row, row.read(http, &ask, &[], &followed, 1).map_err(said)?, row.credit(&ask));
            }
        }
        ["find", words @ ..] if !words.is_empty() && (words.len() == 1 || kind(words[0]).is_none()) => {
            for row in front::found(&ask, &[], &words.join(" ")) {
                show(&row, row.read(http, &ask, &[], &[], 1).map_err(said)?, row.credit(&ask));
            }
        }
        ["sources"] => {
            for source in front::SOURCES {
                let on = if ask.has(source.plugin) { "on " } else { "off" };
                println!("{on} {:<22} {:<18} {}", source.plugin, source.name, source.about);
            }
        }
        [switch @ ("switch-on" | "switch-off"), plugin] => {
            let source = front::SOURCES.iter().find(|source| source.plugin == *plugin);
            let source = source.ok_or("there is no such source: see books sources")?;
            front::Choices::switch(&files.choices, source.plugin, *switch == "switch-on").map_err(said)?;
        }
        [what, rest @ ..] if kind(what).is_some() && rest.len() < 2 => {
            let page = rest.first().map_or(Some(1), |page| page.parse().ok()).ok_or("a page is a number")?;
            print(&books::popular(http, &ask, kind(what).unwrap_or(Kind::Book), page).map_err(said)?);
        }
        ["find", what, words @ ..] if kind(what).is_some() && !words.is_empty() => {
            print(&books::find(http, &ask, kind(what).unwrap_or(Kind::Book), &words.join(" ")).map_err(said)?)
        }
        ["show", id] => match books::details(http, &ask, title(id)?).map_err(said)? {
            Some(details) => page(http, &ask, &details),
            None => println!("Family mode leaves this title out."),
        },
        ["follow", what] => {
            let (feed, id, cover, min_age) = match webtoon::feed_of(what) {
                Some(feed) => (feed, None, None, None),
                None => {
                    let found = books::details(http, &ask, title(what)?).map_err(said)?;
                    let found = found.ok_or("Family mode leaves this title out.")?;
                    let feed = found.feed.ok_or("WEBTOON does not have this one.")?;
                    (feed, Some(found.title.id), found.title.cover, found.title.min_age)
                }
            };
            let series = webtoon::read(http, &ask, &feed).map_err(said)?;
            let name = series.name.clone();
            let seen = series.episodes.first().map_or(0, |episode| episode.published);
            let followed = following::Followed { feed, name: series.name, cover, id, min_age, seen };
            following::follow(&file, followed).map_err(said)?;
            println!("Following {name}. {} episodes are in its feed.", series.episodes.len());
        }
        ["unfollow", feed] => {
            let feed = webtoon::feed_of(feed).ok_or("give the address of the series at WEBTOON")?;
            following::unfollow(&file, &feed).map_err(said)?;
        }
        ["on", address, name @ ..] if name.len() < 2 => on(http, address, name.first().copied().unwrap_or_default())?,
        ["free"] => {
            for catalogue in &opds::PUBLIC {
                println!("{} ({})", catalogue.name, catalogue.page);
                for entry in opds::public(http, &ask, catalogue).map_err(said)?.entries {
                    let page = entry.page.or(entry.files.first().map(|file| file.url.clone())).unwrap_or_default();
                    println!("  {} [{}] {page}", entry.name, entry.by.join(", "));
                }
            }
        }
        ["new"] => {
            let followed = following::all(&file).map_err(said)?;
            let (found, failed) = following::new(http, &ask, &followed);
            for new in &found {
                for episode in &new.episodes {
                    println!("{}: {} {}", new.series.name, episode.name, episode.url);
                }
                let newest = new.episodes.iter().map(|episode| episode.published).max().unwrap_or(0);
                following::seen(&file, &new.series.feed, newest).map_err(said)?;
            }
            println!("{} series followed, {} with something new", followed.len(), found.len());
            for name in failed {
                println!("could not ask about {name}");
            }
        }
        _ => {
            return Err("books, books books|audiobooks|comics [page], books find [books|audiobooks|comics] <words>, books sources, books switch-on|switch-off <source>, books show <id>, books follow <id|address>, books unfollow <address>, books new, books on <address> [name] or books free".into())
        }
    }
    Ok(())
}

/// A row of the front page or of a search.
fn show(row: &front::Row, shown: front::Shown, credit: Option<(&str, &str)>) {
    if shown.cards.is_empty() {
        return;
    }
    println!("{}", row.title());
    for card in shown.cards {
        let leads = match card.opens {
            front::Opens::Page(id) => id.to_string(),
            front::Opens::Address(address) | front::Opens::Own(address) => address,
        };
        println!("  {} [{}] {} {leads}", card.name, card.by.join(", "), card.form.label());
    }
    if let Some((words, address)) = credit {
        println!("  {words} {address}");
    }
}

/// What is on the person's own server. The sign-in is good for this once: it goes into a
/// file in a folder of its own, and is ended and forgotten at the end.
fn on(http: &dyn Http, address: &str, name: &str) -> Result<(), String> {
    let folder = std::env::temp_dir().join(format!("crumpet-books-{}", crumpet_fetch_accounts::sync::new_device_id()));
    let keeper = secrets::Keeper::new(std::sync::Arc::new(secrets::FileVault::new(folder.join("sign-ins.json"))));
    let password = std::env::var("BOOKS_PASSWORD").unwrap_or_default();
    let asked = (|| {
        for found in book_server::look(http, address)? {
            println!("{} at {}", found.name, found.address);
            if found.signed && name.is_empty() {
                println!("  asks for a name and a password (in BOOKS_PASSWORD)");
                continue;
            }
            let server = book_server::sign_in(http, &keeper, &found, name, &password)?;
            let shelf = book_server::refresh(http, &keeper, &folder, &server);
            let ended = book_server::sign_out(http, &keeper, &folder, &server)?;
            for item in shelf?.items {
                let year = item.year.map(|year| format!(" ({year})")).unwrap_or_default();
                println!("  {:<10} {}{year}, by {} {}", item.form().label(), item.name, item.by.join(", "), item.page);
            }
            println!("  {}", if ended { "signed out there too" } else { "signed out on this device" });
        }
        Ok::<(), crumpet_fetch::Error>(())
    })();
    let _ = std::fs::remove_dir_all(&folder);
    asked.map_err(|e| e.to_string())
}

fn title(id: &str) -> Result<BookId, String> {
    BookId::parse(id).ok_or_else(|| format!("\"{id}\" is not a title (comic:mu-13015731700, audiobook:lv-47)"))
}

fn line(title: &Title) -> String {
    let year = title.year.map(|year| format!(" ({year})")).unwrap_or_default();
    let by = if title.by.is_empty() { String::new() } else { format!(", by {}", title.by.join(", ")) };
    let age = title.min_age.map(|age| format!(", {age}+")).unwrap_or_default();
    let score = title.score.map(|score| format!(", {} of 100", score.of_100)).unwrap_or_default();
    let cover = if title.cover.is_some() { ", cover" } else { "" };
    format!("{:<24} {}{year}{by} [{}{age}{score}{cover}]", title.id.to_string(), title.name, title.form.label())
}

fn print(page: &Page) {
    for title in &page.titles {
        println!("{}", line(title));
    }
    let left_out =
        if page.left_out > 0 { format!(", {} left out by Family mode", page.left_out) } else { String::new() };
    let more = if page.more { ", and more" } else { "" };
    println!("\n{} titles on page {}{left_out}{more}", page.titles.len(), page.page);
    let mut places: Vec<Place> = page.titles.iter().map(|title| title.id.place).collect();
    places.sort();
    places.dedup();
    for place in places {
        let (words, link) = books::credits(place);
        println!("{words} {link}");
    }
}

fn page(http: &dyn Http, ask: &Ask, details: &Details) {
    println!("{}\n\n{}\n", line(&details.title), details.title.about);
    let list = |label: &str, said: &str| {
        if !said.is_empty() {
            println!("{label:<12} {said}");
        }
    };
    list("Also", &details.also.join(" | "));
    list("Genres", &details.genres.join(", "));
    list("Publishers", &details.publishers.join(", "));
    list("Status", &details.status);
    list("Minutes", &details.minutes.map(|minutes| minutes.to_string()).unwrap_or_default());
    list("Cover", details.title.cover.as_deref().unwrap_or_default());
    list("Feed", details.feed.as_deref().unwrap_or_default());
    for way in &details.ways {
        println!("  {:<20} {:<8} {}", way.name, way.language, way.url);
    }
    if details.title.id.place == Place::MangaUpdates {
        let similar = mangaupdates::similar(http, ask, details.title.id, 4).unwrap_or_default();
        list("Similar", &similar.iter().map(|title| title.name.as_str()).collect::<Vec<_>>().join(", "));
    }
    let (words, _) = books::credits(details.title.id.place);
    println!("{words} {}", details.page);
    for from in &details.from {
        println!("The text is from {}, {} ({})", from.source, from.licence, from.link);
    }
}
